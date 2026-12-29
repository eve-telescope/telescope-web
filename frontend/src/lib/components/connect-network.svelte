<script lang="ts">
  // The last page of a login through an app's link: pick the network the
  // app may manage the access list of.
  import { onMount } from 'svelte';

  import { approveConnection } from '#lib/connect.ts';
  import type { ConnectRequest } from '#lib/types.ts';

  let { connect, characterName }: { connect: ConnectRequest; characterName: string } = $props();

  const NEW = 'new';
  // svelte-ignore state_referenced_locally
  let selected = $state(String(connect.networks[0]?.id ?? NEW));
  let newName = $state('');
  // Busy until the page runs: a click before that would submit the form
  // natively and lose the login.
  let busy = $state(true);
  let connected = $state(false);
  let problem = $state<string | null>(null);

  onMount(() => {
    busy = false;
  });

  async function approve(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = await approveConnection(
      connect,
      selected === NEW ? { network_name: newName } : { network_id: Number(selected) },
    );
    connected = problem === null;
    busy = false;
  }

  const field =
    'w-full rounded border border-eve-border bg-eve-bg-2 px-3 py-2 text-sm text-eve-text-1 focus:border-eve-cyan focus:outline-none';
</script>

<div class="flex min-h-screen items-center justify-center bg-eve-bg-0 p-4">
  <div class="w-full max-w-md space-y-6 text-center">
    {#if connected}
      <div class="mb-2 text-4xl text-eve-cyan">&#x2713;</div>
      <h1 class="text-xl font-bold tracking-wider text-eve-text-1">{connect.name} is connected</h1>
      <p class="text-sm text-eve-text-2">You can close this page.</p>
    {:else}
      <h1 class="text-xl font-bold tracking-wider text-eve-text-1">
        Connect {connect.name}?
      </h1>
      <p class="text-sm text-eve-text-2">
        It will be able to add and remove who has access to the network you pick, managers included.
        It cannot read your intel or touch your other networks. Only continue if you asked for this
        link yourself.
      </p>

      <form class="space-y-4 text-left" onsubmit={approve}>
        <label class="block space-y-1">
          <span class="text-[10px] tracking-widest text-eve-text-3">NETWORK</span>
          <select class={field} bind:value={selected}>
            {#each connect.networks as network (network.id)}
              <option value={String(network.id)}>{network.name}</option>
            {/each}
            <option value={NEW}>Create a new network</option>
          </select>
        </label>

        {#if selected === NEW}
          <label class="block space-y-1">
            <span class="text-[10px] tracking-widest text-eve-text-3">NAME</span>
            <input class={field} bind:value={newName} required maxlength="255" />
          </label>
        {/if}

        {#if problem}
          <p class="text-sm text-eve-red" role="alert">{problem}</p>
        {/if}

        <button
          class="w-full cursor-pointer rounded bg-eve-cyan py-3 text-sm font-bold tracking-wider text-eve-bg-0 transition-all hover:bg-eve-cyan-dim disabled:cursor-default disabled:opacity-50"
          disabled={busy}
        >
          CONNECT
        </button>
      </form>

      <p class="text-xs text-eve-text-3">Logged in as {characterName}</p>
    {/if}
  </div>
</div>
