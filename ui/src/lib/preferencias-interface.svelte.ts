export type ModoInterface = 'compacta' | 'expandida';
type Persistencia = Pick<Storage, 'getItem' | 'setItem'>;
const CHAVE = 'sheeshcord:interface';

export class PreferenciasInterface {
  modo = $state<ModoInterface>('expandida');
  private storage: Persistencia | null = null;

  constructor(storage?: Persistencia | null) {
    try {
      this.storage = storage === undefined ? localStorage : storage;
      const modo = this.storage?.getItem(CHAVE);
      if (modo === 'compacta' || modo === 'expandida') this.modo = modo;
    } catch { /* Preferências em memória continuam disponíveis. */ }
  }

  setModo(modo: ModoInterface) {
    this.modo = modo;
    try { this.storage?.setItem(CHAVE, modo); } catch { /* Storage pode estar bloqueado. */ }
  }
}

export const preferenciasInterface = new PreferenciasInterface();
