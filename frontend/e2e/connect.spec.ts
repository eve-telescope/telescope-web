// Connecting an app to a network through its link, signed in by the demo
// login (the callback of a login without EVE SSO).
import { expect, test, type APIRequestContext } from '@playwright/test';

import { psql, resetDatabase, seedDemo, trackJavascriptErrors } from './helpers.ts';

test.beforeEach(() => {
  resetDatabase();
  seedDemo();
});

async function ask(request: APIRequestContext): Promise<{ page: string; code: string }> {
  const response = await request.post('/api/connections', { data: { name: 'Standing Bot' } });
  expect(response.status()).toBe(201);
  const { url, code } = await response.json();
  return { page: `/demo-login${new URL(url).search}`, code };
}

test('connects an app to one of the pilots networks', async ({ page, request }) => {
  const noErrors = trackJavascriptErrors(page);
  const { page: path, code } = await ask(request);
  await page.goto(path);
  await expect(page.getByRole('heading')).toHaveText('Connect Standing Bot?');
  await page.getByLabel('NETWORK').selectOption('Home Defense');
  await page.getByRole('button', { name: 'CONNECT' }).click();
  await expect(page.getByRole('heading')).toHaveText('Standing Bot is connected');

  const answer = await request.post('/api/connections/token', { data: { code } });
  expect(answer.status()).toBe(200);
  const { token, network } = await answer.json();
  expect(network.name).toBe('Home Defense');
  const access = await request.get(`/api/networks/${network.id}/access`, {
    headers: { Authorization: `Bearer ${token}` },
  });
  expect(access.status()).toBe(200);
  noErrors();
});

test('creates a network for the app', async ({ page, request }) => {
  const { page: path, code } = await ask(request);
  await page.goto(path);
  await page.getByLabel('NETWORK').selectOption('Create a new network');
  await page.getByLabel('NAME').fill('Corp Intel');
  await page.getByRole('button', { name: 'CONNECT' }).click();
  await expect(page.getByRole('heading')).toHaveText('Standing Bot is connected');
  const answer = await request.post('/api/connections/token', { data: { code } });
  expect((await answer.json()).network.name).toBe('Corp Intel');
});

test('says when the link expired before the pilot approved', async ({ page, request }) => {
  const { page: path } = await ask(request);
  await page.goto(path);
  // The api's clock counts whole seconds.
  psql("update connections set expires_at = now() - interval '1 second'");
  await page.getByRole('button', { name: 'CONNECT' }).click();
  await expect(page.getByRole('alert')).toHaveText(
    'This link has expired. Ask Standing Bot for a new one.',
  );
});
