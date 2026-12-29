<script lang="ts">
  import LoginResult from '#lib/components/login-result.svelte';

  let { data } = $props();
</script>

<LoginResult {data} />
