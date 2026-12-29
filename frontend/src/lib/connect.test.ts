import { describe, expect, it } from 'vitest';

import { approveConnection } from './connect.ts';

const request = { name: 'Standing Bot', approval: 'secret', networks: [] };

function answering(status: number, body: string) {
  const calls: [string, RequestInit | undefined][] = [];
  const fetch = async (url: RequestInfo | URL, init?: RequestInit) => {
    calls.push([String(url), init]);
    return new Response(body, { status });
  };
  return { calls, fetch: fetch as typeof globalThis.fetch };
}

describe('approveConnection', () => {
  it('sends the choice with the approval code', async () => {
    const { calls, fetch } = answering(200, '{"message":"Connected"}');
    expect(await approveConnection(request, { network_id: 7 }, fetch)).toBeNull();
    expect(calls).toEqual([
      [
        '/api/connections/approve',
        {
          method: 'POST',
          headers: {
            Accept: 'application/json',
            Authorization: 'Bearer secret',
            'Content-Type': 'application/json',
          },
          body: '{"network_id":7}',
        },
      ],
    ]);
  });

  it('says when the link has expired', async () => {
    const { fetch } = answering(410, '{"message":"This connection has expired."}');
    expect(await approveConnection(request, { network_id: 7 }, fetch)).toBe(
      'This link has expired. Ask Standing Bot for a new one.',
    );
  });

  it('passes on what the api says, or the message of the status', async () => {
    const invalid = answering(422, '{"message":"The network name field is required."}');
    expect(await approveConnection(request, { network_name: '' }, invalid.fetch)).toBe(
      'The network name field is required.',
    );
    const broken = answering(503, 'not json');
    expect(await approveConnection(request, { network_id: 7 }, broken.fetch)).toBe(
      'Service Unavailable',
    );
  });

  it('says when the api cannot be reached', async () => {
    const fetch = async () => {
      throw new TypeError('failed');
    };
    expect(await approveConnection(request, { network_id: 7 }, fetch)).toBe(
      'Telescope could not be reached. Try again.',
    );
  });
});
