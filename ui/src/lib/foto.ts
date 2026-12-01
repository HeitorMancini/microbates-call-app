// Prepara a foto de perfil no cliente: valida o arquivo antes de qualquer envio e reduz
// para no máximo 512 px (o servidor ainda decodifica e recodifica para 256×256 WebP).

export const FOTO_MAX_BYTES = 10 * 1024 * 1024;
export const FOTO_LADO_MAX = 512;
export const FOTO_TIPOS = ['image/png', 'image/jpeg', 'image/webp'];

export async function prepararFoto(file: File): Promise<Blob> {
  if (!FOTO_TIPOS.includes(file.type)) throw new Error('Escolha uma imagem PNG, JPEG ou WebP.');
  if (file.size > FOTO_MAX_BYTES) throw new Error('A foto é grande demais (máximo de 10 MiB).');

  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(file);
  } catch {
    throw new Error('Não foi possível ler essa imagem.');
  }

  try {
    const escala = Math.min(1, FOTO_LADO_MAX / Math.max(bitmap.width, bitmap.height));
    const canvas = document.createElement('canvas');
    canvas.width = Math.max(1, Math.round(bitmap.width * escala));
    canvas.height = Math.max(1, Math.round(bitmap.height * escala));
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('Não foi possível preparar a imagem.');
    ctx.drawImage(bitmap, 0, 0, canvas.width, canvas.height);

    const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/webp', 0.9));
    if (!blob) throw new Error('Não foi possível preparar a imagem.');
    return blob;
  } finally {
    bitmap.close?.();
  }
}
