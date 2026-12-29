<script lang="ts">
  // What a login ends with when it does not go home: the desktop app's
  // token, or the network to connect an app to.
  import AuthToken from '#lib/components/auth-token.svelte';
  import ConnectNetwork from '#lib/components/connect-network.svelte';
  import PageHead from '#lib/components/page-head.svelte';
  import type { LoginProps } from '#lib/types.ts';

  let { data }: { data: LoginProps } = $props();
</script>

{#if 'connect' in data}
  <PageHead title="Connect an app" />
  <ConnectNetwork connect={data.connect} characterName={data.characterName} />
{:else}
  <PageHead title="Authentication" />
  <AuthToken token={data.token} deepLink={data.deepLink} characterName={data.characterName} />
{/if}
