import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import CodigoEmail from './CodigoEmail.svelte';

function codeInput(initial = '') {
  let value = initial;
  const onchange = (next: string) => {
    value = next;
    void view.rerender({value,onchange});
  };
  const view = render(CodigoEmail,{value,onchange});
  return { inputs:screen.getAllByRole('textbox') as HTMLInputElement[], value:()=>value };
}

describe('CodigoEmail', () => {
  it('preserva_zero_inicial_e_distribui_colagem', async () => {
    const {inputs,value} = codeInput();
    await fireEvent.paste(inputs[0],{clipboardData:{getData:()=> '000-123'}});
    expect(value()).toBe('000123');
    expect(inputs.map((input)=>input.value).join('')).toBe('000123');
    expect(inputs[5]).toHaveFocus();
    expect(inputs[0]).toHaveAttribute('type','text');
    expect(inputs[0]).toHaveAttribute('inputmode','numeric');
  });

  it('autofill_primeiro_campo_distribui_seis', async () => {
    const {inputs,value} = codeInput();
    await fireEvent.input(inputs[0],{target:{value:'000123'}});
    expect(value()).toBe('000123');
    expect(inputs.map((input)=>input.value).join('')).toBe('000123');
    expect(screen.getByLabelText('Dígito 6 de 6')).toBe(inputs[5]);
  });

  it('backspace_setas_e_foco', async () => {
    const {inputs,value} = codeInput('000123');
    inputs[3].focus();
    await fireEvent.keyDown(inputs[3],{key:'ArrowLeft'});
    expect(inputs[2]).toHaveFocus();
    await fireEvent.keyDown(inputs[2],{key:'ArrowRight'});
    expect(inputs[3]).toHaveFocus();
    await fireEvent.keyDown(inputs[3],{key:'Backspace'});
    expect(value()).toBe('000 23');
    await fireEvent.keyDown(inputs[3],{key:'Backspace'});
    expect(inputs[2]).toHaveFocus();
    expect(value()).toBe('00  23');
  });

  it('rejects non-ASCII paste without erasing a valid code', async () => {
    const {inputs,value} = codeInput('000123');
    await fireEvent.paste(inputs[0],{clipboardData:{getData:()=> '00A123'}});
    expect(value()).toBe('000123');
    expect(screen.getByRole('alert')).toBeVisible();
    expect(inputs[0]).toHaveAttribute('aria-invalid','true');
  });
});
