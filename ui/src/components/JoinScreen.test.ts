import { render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import { createMockBackend } from '../lib/mock';
import { RoomStore } from '../lib/room.svelte';
import JoinScreen from './JoinScreen.svelte';

// Placeholder mínimo até a Tarefa 8 (cadastro/login + convite). Só garante que o
// componente renderiza sem o formulário antigo de nome/senha da sala.
describe('JoinScreen (placeholder)', () => {
  it('renderiza sem o formulário antigo de nome/senha', () => {
    const store = new RoomStore(
      createMockBackend({ latencyMs: 0, autoSpeak: false, frames: false }),
      () => Promise.reject(new Error('sem conta')),
    );
    render(JoinScreen, { store });
    expect(screen.queryByLabelText('Nome')).toBeNull();
    expect(screen.queryByLabelText('Senha da sala')).toBeNull();
    expect(screen.getByText(/tela de entrada/i)).toBeInTheDocument();
  });
});
