import { errorMessage } from './errors.ts';
import type { ConnectRequest } from './types.ts';

/** What the pilot picked: one of their networks, or a new one. */
export type NetworkChoice = { network_id: number } | { network_name: string };

/**
 * Approves an app's connection. Answers `null` when it worked, otherwise
 * what to tell the pilot. The approval code goes along as the bearer
 * token; no cookie is involved.
 */
export async function approveConnection(
  request: ConnectRequest,
  choice: NetworkChoice,
  fetch: typeof globalThis.fetch = globalThis.fetch,
): Promise<string | null> {
  let response: Response;
  try {
    response = await fetch('/api/connections/approve', {
      method: 'POST',
      headers: {
        Accept: 'application/json',
        Authorization: `Bearer ${request.approval}`,
        'Content-Type': 'application/json',
      },
      body: JSON.stringify(choice),
    });
  } catch {
    return 'Telescope could not be reached. Try again.';
  }
  if (response.ok) {
    return null;
  }
  if (response.status === 410) {
    return `This link has expired. Ask ${request.name} for a new one.`;
  }
  const body = await response.json().catch(() => null);
  return body?.message ?? errorMessage(response.status);
}
