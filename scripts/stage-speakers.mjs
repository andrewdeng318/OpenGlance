// Placeholder so a checkout can bundle without the optional diarization model.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const dest = path.join(root, 'src-tauri/resources/speakers');
const model = path.join(dest, 'Sortformer_v2.1.mlmodelc');
fs.mkdirSync(model, { recursive: true });
const helper = path.join(dest, 'OpenGlanceSpeakers');
if (!fs.existsSync(helper)) fs.writeFileSync(helper, '');
if (!fs.existsSync(path.join(model, 'coremldata.bin')) && !fs.existsSync(path.join(model, '.keep'))) {
  fs.writeFileSync(path.join(model, '.keep'), '');
}
