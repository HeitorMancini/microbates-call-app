import { render } from '@testing-library/svelte';
import { blobatar } from 'blobatar';
import { tick } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { criarAuth } from '../test/fabrica';
import Avatar from './Avatar.svelte';

const movimento = vi.hoisted(() => ({ current: false }));
vi.mock('svelte/motion', () => ({ prefersReducedMotion: movimento }));
afterEach(() => { movimento.current = false; });

describe('Avatar', () => {
  it('anima o próprio blob pelo username mesmo recebendo outro nome de exibição', async () => {
    const auth = criarAuth({ username: 'ana', displayName: 'Outro nome' });
    const props = { auth, userId: auth.user!.id, nome: 'Outro nome', avatarKey: null };
    const h = render(Avatar, props);
    const esperado = new DOMParser().parseFromString(blobatar('ana'), 'image/svg+xml').querySelector('path')!.getAttribute('d');
    expect(h.container.querySelector('svg.imagem-avatar path')).toHaveAttribute('d', esperado);
    auth.user = { ...auth.user!, displayName: 'Nome alterado' };
    await h.rerender({ ...props, nome: 'Nome alterado' });
    await tick();
    expect(h.container.querySelector('svg.imagem-avatar path')).toHaveAttribute('d', esperado);
  });

  it('usa imagem estática quando o usuário reduz movimentos', () => {
    movimento.current = true;
    const auth = criarAuth();
    const h = render(Avatar, { auth, userId: auth.user!.id, nome: 'ana', avatarKey: null });
    expect(h.container.querySelector('img.imagem-avatar')).not.toBeNull();
    expect(h.container.querySelector('svg.imagem-avatar')).toBeNull();
  });
});
