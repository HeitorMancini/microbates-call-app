import { render, screen, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { createMockBackend } from '../lib/mock';
import { RoomStore } from '../lib/room.svelte';
import type { Call, Roda } from '../lib/types';
import ControlBar from './ControlBar.svelte';

vi.stubGlobal('ResizeObserver', class {
  observe() {}
  disconnect() {}
});

const roda: Roda = {
  id: 'roda-1',
  name: 'Roda Teste',
  ownerId: 'user-1',
  channelId: 'channel-1',
  memberCount: 1,
  role: 'owner',
  calls: [],
  unread: 0,
};
const call: Call = { id: 'call-1', rodaId: roda.id, name: 'resenha', position: 0 };
roda.calls = [call];

async function setup() {
  const store = new RoomStore(createMockBackend({ latencyMs: 0, autoSpeak: false, frames: false }), () => Promise.resolve('tok'));
  await store.join(roda, call, 'ws://h');
  render(ControlBar, { store });
  return { store, user: userEvent.setup() };
}

describe('ControlBar', () => {
  it('botão Mudo alterna aria-pressed e o estado do participante', async () => {
    const { store, user } = await setup();
    const mute = screen.getByRole('button', { name: 'Mudo' });
    expect(mute).toHaveAttribute('aria-pressed', 'false');
    await user.click(mute);
    expect(mute).toHaveAttribute('aria-pressed', 'true');
    expect(store.local?.muted).toBe(true);
    await user.click(mute);
    expect(mute).toHaveAttribute('aria-pressed', 'false');
  });

  it('Ensurdecer também marca Mudo', async () => {
    const { user } = await setup();
    await user.click(screen.getByRole('button', { name: 'Ensurdecer' }));
    expect(screen.getByRole('button', { name: 'Ensurdecer' })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByRole('button', { name: 'Mudo' })).toHaveAttribute('aria-pressed', 'true');
  });

  it('compartilha tela pelo diálogo com fonte e qualidade', async () => {
    const { store, user } = await setup();
    await user.click(screen.getByRole('button', { name: 'Compartilhar tela' }));
    const dialog = await screen.findByRole('dialog', { name: 'Compartilhar tela' });
    expect(dialog).toBeVisible();
    await user.click(await screen.findByRole('radio', { name: /^Jogo/ }));
    await user.click(screen.getByRole('radio', { name: /720p/ }));
    await user.click(within(dialog).getByRole('button', { name: 'Compartilhar tela' }));
    expect(store.sharing).toBe(true);
    expect(store.sharePreset).toBe('720p30');
    await user.click(screen.getByRole('button', { name: 'Parar de compartilhar' }));
    expect(store.sharing).toBe(false);
  });

});
