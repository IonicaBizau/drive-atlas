<script lang="ts">
  import { confirmState, toasts } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";

  function close(v: boolean) {
    confirmState.open = false;
    confirmState.resolve?.(v);
    confirmState.resolve = null;
  }
  function onkey(e: KeyboardEvent) {
    if (!confirmState.open) return;
    if (e.key === "Escape") close(false);
    if (e.key === "Enter") close(true);
  }
</script>

<svelte:window onkeydown={onkey} />

{#if confirmState.open}
  <div class="backdrop" role="presentation" onclick={() => close(false)}>
    <div class="modal card fade-up" role="dialog" aria-modal="true" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={() => {}}>
      <div class="mi" class:danger={confirmState.danger}><Icon name={confirmState.danger ? "trash" : "info"} size={20} /></div>
      <h2>{confirmState.title}</h2>
      <p class="muted">{confirmState.body}</p>
      <div class="btns">
        <button class="btn" onclick={() => close(false)}>Cancel</button>
        <button class="btn {confirmState.danger ? 'danger' : 'primary'}" onclick={() => close(true)}>{confirmState.confirm}</button>
      </div>
    </div>
  </div>
{/if}

<div class="toasts">
  {#each toasts as t (t.id)}
    <div class="toast card fade-up {t.kind}">
      <Icon name={t.kind === "ok" ? "check" : t.kind === "error" ? "alert" : "info"} size={17} />
      <div>
        <div class="tt">{t.title}</div>
        {#if t.body}<div class="tb muted">{t.body}</div>{/if}
      </div>
    </div>
  {/each}
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(10, 14, 22, 0.42);
    backdrop-filter: blur(3px);
    display: grid;
    place-items: center;
    z-index: 50;
  }
  .modal {
    width: 440px;
    padding: 24px;
    box-shadow: var(--shadow-lg);
  }
  .mi {
    width: 40px;
    height: 40px;
    border-radius: 12px;
    display: grid;
    place-items: center;
    background: var(--accent-soft);
    color: var(--accent);
    margin-bottom: 14px;
  }
  .mi.danger {
    background: var(--danger-soft);
    color: var(--danger);
  }
  p {
    margin: 8px 0 22px;
    line-height: 1.55;
  }
  .btns {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  .toasts {
    position: fixed;
    right: 20px;
    bottom: 20px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    z-index: 60;
    width: 360px;
  }
  .toast {
    display: flex;
    gap: 11px;
    padding: 13px 15px;
    box-shadow: var(--shadow-lg);
  }
  .toast.ok :global(svg) {
    color: var(--ok);
  }
  .toast.error :global(svg) {
    color: var(--danger);
  }
  .toast.info :global(svg) {
    color: var(--accent);
  }
  .tt {
    font-weight: 600;
  }
  .tb {
    font-size: 12.5px;
    margin-top: 2px;
    word-break: break-word;
  }
</style>
