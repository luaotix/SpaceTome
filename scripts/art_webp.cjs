// Asset authoring only. The build consumes checked-in lossless WebP files.
const {execFileSync} = require('node:child_process');
const {writeFileSync} = require('node:fs');

module.exports = function writeArt(file, png) {
  const bytes = execFileSync(process.env.CWEBP || 'cwebp',
    ['-quiet', '-lossless', '-exact', '-m', '6', '-q', '100', '-mt', '-o', '-', '--', '-'],
    {input: png, maxBuffer: 16 * 1024 * 1024, windowsHide: true});
  if (bytes.toString('ascii', 8, 16) !== 'WEBPVP8L') throw new Error('Expected lossless WebP');
  writeFileSync(file, bytes);
};
