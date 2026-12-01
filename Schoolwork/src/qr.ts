import { toString } from 'qrcode';

export function renderQRCodeSVG(text: string): Promise<string> {
  return toString(text, { type: 'svg', errorCorrectionLevel: 'M', margin: 4, width: 320 });
}
