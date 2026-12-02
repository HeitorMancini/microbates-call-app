import { fireEvent, render, screen } from '@testing-library/svelte';
import { createRawSnippet } from 'svelte';
import { expect, it, vi } from 'vitest';
import Dialog from './Dialog.svelte';

it('clique no padding mantém o modal aberto; somente fora da caixa fecha', async () => {
  render(Dialog, {
    open: true, title: 'Preferências', id: 'teste',
    children: createRawSnippet(() => ({ render: () => '<p>Conteúdo do modal</p>' })),
  });
  const dialog = screen.getByRole('dialog');
  vi.spyOn(dialog, 'getBoundingClientRect').mockReturnValue(new DOMRect(50, 50, 300, 400));
  await fireEvent.click(dialog, { clientX: 60, clientY: 60 });
  expect(dialog).toHaveAttribute('open');
  expect(screen.getByText('Conteúdo do modal')).toBeInTheDocument();
  await fireEvent.click(dialog, { clientX: 10, clientY: 10 });
  expect(dialog).not.toHaveAttribute('open');
  expect(screen.queryByText('Conteúdo do modal')).toBeNull();
});
