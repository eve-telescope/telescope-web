import type { PageServerLoad } from './$types';

import { loadPage } from '#lib/server/api.ts';
import type { LoginProps } from '#lib/types.ts';

// The EVE SSO callback: the api checks the login and either sends the
// browser home (website sign-in) or answers what this page shows: the
// desktop token, or the network to connect an app to.
export const load: PageServerLoad = (event) => loadPage<LoginProps>(event);
