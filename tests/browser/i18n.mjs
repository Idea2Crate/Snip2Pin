import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';

const catalogue = JSON.parse(execFileSync(process.env.CARGO ?? 'cargo', [
  'xtask', 'preview-i18n',
], {
  cwd: new URL('../../', import.meta.url),
  encoding: 'utf8',
}));

export function translations(locale) {
  const language = locale.toLowerCase().split('-')[0];
  const text = catalogue[language];
  assert.ok(text, `Unsupported test locale: ${locale}`);
  return text;
}
