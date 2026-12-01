// Pure-TypeScript ISO/IEC 18004 QR Code generator (Byte mode, ECC Level L, Versions 1..9)
// Zero external dependencies. Supports up to 230 UTF-8 bytes cleanly.

interface QrVersionSpec {
  version: number;
  size: number;
  dataCodewordsPerBlock: number;
  eccCodewordsPerBlock: number;
  blocks: number;
  alignCenters: number[];
}

const QR_VERSIONS_L: readonly QrVersionSpec[] = [
  { version: 1, size: 21, dataCodewordsPerBlock: 19, eccCodewordsPerBlock: 7, blocks: 1, alignCenters: [] },
  { version: 2, size: 25, dataCodewordsPerBlock: 34, eccCodewordsPerBlock: 10, blocks: 1, alignCenters: [6, 18] },
  { version: 3, size: 29, dataCodewordsPerBlock: 55, eccCodewordsPerBlock: 15, blocks: 1, alignCenters: [6, 22] },
  { version: 4, size: 33, dataCodewordsPerBlock: 80, eccCodewordsPerBlock: 20, blocks: 1, alignCenters: [6, 26] },
  { version: 5, size: 37, dataCodewordsPerBlock: 108, eccCodewordsPerBlock: 26, blocks: 1, alignCenters: [6, 30] },
  { version: 6, size: 41, dataCodewordsPerBlock: 68, eccCodewordsPerBlock: 18, blocks: 2, alignCenters: [6, 34] },
  { version: 7, size: 45, dataCodewordsPerBlock: 78, eccCodewordsPerBlock: 20, blocks: 2, alignCenters: [6, 22, 38] },
  { version: 8, size: 49, dataCodewordsPerBlock: 97, eccCodewordsPerBlock: 24, blocks: 2, alignCenters: [6, 24, 42] },
  { version: 9, size: 53, dataCodewordsPerBlock: 116, eccCodewordsPerBlock: 30, blocks: 2, alignCenters: [6, 26, 46] },
];

// GF(256) with primitive polynomial 0x11d (x^8 + x^4 + x^3 + x^2 + 1)
const GF_EXP = new Uint8Array(512);
const GF_LOG = new Uint8Array(256);
(() => {
  let x = 1;
  for (let i = 0; i < 255; i++) {
    GF_EXP[i] = x;
    GF_LOG[x] = i;
    x <<= 1;
    if (x & 0x100) x ^= 0x11d;
  }
  for (let i = 255; i < 512; i++) {
    GF_EXP[i] = GF_EXP[i - 255];
  }
})();

function gfMul(a: number, b: number): number {
  if (a === 0 || b === 0) return 0;
  return GF_EXP[GF_LOG[a] + GF_LOG[b]];
}

function rsGeneratorPoly(degree: number): Uint8Array {
  let poly = new Uint8Array([1]);
  for (let i = 0; i < degree; i++) {
    const next = new Uint8Array(poly.length + 1);
    const factor = GF_EXP[i];
    for (let j = 0; j < poly.length; j++) {
      next[j] ^= poly[j];
      next[j + 1] ^= gfMul(poly[j], factor);
    }
    poly = next;
  }
  return poly;
}

function rsRemainder(data: Uint8Array, eccLen: number): Uint8Array {
  const gen = rsGeneratorPoly(eccLen);
  const res = new Uint8Array(eccLen);
  for (let i = 0; i < data.length; i++) {
    const factor = data[i] ^ res[0];
    res.copyWithin(0, 1);
    res[eccLen - 1] = 0;
    for (let j = 0; j < eccLen; j++) {
      res[j] ^= gfMul(gen[j + 1], factor);
    }
  }
  return res;
}

function pushBits(buf: number[], val: number, len: number): void {
  for (let i = len - 1; i >= 0; i--) {
    buf.push((val >> i) & 1);
  }
}

function encodeDataCodewords(bytes: Uint8Array, spec: QrVersionSpec): Uint8Array {
  const totalData = spec.dataCodewordsPerBlock * spec.blocks;
  const bits: number[] = [];
  // Byte mode (0100) + 8-bit length (valid for versions 1..9)
  pushBits(bits, 0b0100, 4);
  pushBits(bits, bytes.length, 8);
  for (let i = 0; i < bytes.length; i++) {
    pushBits(bits, bytes[i], 8);
  }
  const maxBits = totalData * 8;
  const terminator = Math.min(4, maxBits - bits.length);
  pushBits(bits, 0, terminator);
  while (bits.length % 8 !== 0) bits.push(0);

  const out = new Uint8Array(totalData);
  let byteIdx = 0;
  for (let i = 0; i < bits.length; i += 8) {
    let v = 0;
    for (let b = 0; b < 8; b++) v = (v << 1) | bits[i + b];
    out[byteIdx++] = v;
  }
  const padBytes = [0xec, 0x11];
  let padIdx = 0;
  while (byteIdx < totalData) {
    out[byteIdx++] = padBytes[padIdx % 2];
    padIdx++;
  }
  return out;
}

function buildFinalCodewords(data: Uint8Array, spec: QrVersionSpec): Uint8Array {
  const dataBlocks: Uint8Array[] = [];
  const eccBlocks: Uint8Array[] = [];
  let offset = 0;
  for (let b = 0; b < spec.blocks; b++) {
    const slice = data.subarray(offset, offset + spec.dataCodewordsPerBlock);
    offset += spec.dataCodewordsPerBlock;
    dataBlocks.push(slice);
    eccBlocks.push(rsRemainder(slice, spec.eccCodewordsPerBlock));
  }
  const result = new Uint8Array(
    spec.blocks * (spec.dataCodewordsPerBlock + spec.eccCodewordsPerBlock),
  );
  let idx = 0;
  for (let i = 0; i < spec.dataCodewordsPerBlock; i++) {
    for (let b = 0; b < spec.blocks; b++) result[idx++] = dataBlocks[b][i];
  }
  for (let i = 0; i < spec.eccCodewordsPerBlock; i++) {
    for (let b = 0; b < spec.blocks; b++) result[idx++] = eccBlocks[b][i];
  }
  return result;
}

function makeGrid(size: number): { modules: boolean[][]; isFunction: boolean[][] } {
  const modules = Array.from({ length: size }, () => Array<boolean>(size).fill(false));
  const isFunction = Array.from({ length: size }, () => Array<boolean>(size).fill(false));
  return { modules, isFunction };
}

function setFunc(
  modules: boolean[][],
  isFunction: boolean[][],
  r: number,
  c: number,
  dark: boolean,
): void {
  modules[r][c] = dark;
  isFunction[r][c] = true;
}

function drawFinder(
  modules: boolean[][],
  isFunction: boolean[][],
  top: number,
  left: number,
): void {
  const size = modules.length;
  for (let dr = -1; dr <= 7; dr++) {
    for (let dc = -1; dc <= 7; dc++) {
      const r = top + dr;
      const c = left + dc;
      if (r < 0 || r >= size || c < 0 || c >= size) continue;
      const inBox = dr >= 0 && dr <= 6 && dc >= 0 && dc <= 6;
      const dark =
        inBox &&
        (dr === 0 ||
          dr === 6 ||
          dc === 0 ||
          dc === 6 ||
          (dr >= 2 && dr <= 4 && dc >= 2 && dc <= 4));
      setFunc(modules, isFunction, r, c, dark);
    }
  }
}

function drawAlignment(
  modules: boolean[][],
  isFunction: boolean[][],
  cr: number,
  cc: number,
): void {
  for (let dr = -2; dr <= 2; dr++) {
    for (let dc = -2; dc <= 2; dc++) {
      const dark =
        Math.abs(dr) === 2 || Math.abs(dc) === 2 || (dr === 0 && dc === 0);
      setFunc(modules, isFunction, cr + dr, cc + dc, dark);
    }
  }
}

function drawFunctionPatterns(
  modules: boolean[][],
  isFunction: boolean[][],
  spec: QrVersionSpec,
): void {
  const size = spec.size;
  drawFinder(modules, isFunction, 0, 0);
  drawFinder(modules, isFunction, 0, size - 7);
  drawFinder(modules, isFunction, size - 7, 0);

  // Timing patterns
  for (let i = 8; i < size - 8; i++) {
    const dark = i % 2 === 0;
    if (!isFunction[6][i]) setFunc(modules, isFunction, 6, i, dark);
    if (!isFunction[i][6]) setFunc(modules, isFunction, i, 6, dark);
  }

  // Alignment patterns
  const centers = spec.alignCenters;
  for (let i = 0; i < centers.length; i++) {
    for (let j = 0; j < centers.length; j++) {
      if (
        (i === 0 && j === 0) ||
        (i === 0 && j === centers.length - 1) ||
        (i === centers.length - 1 && j === 0)
      ) {
        continue;
      }
      drawAlignment(modules, isFunction, centers[i], centers[j]);
    }
  }

  // Reserve format info + dark module
  setFunc(modules, isFunction, size - 8, 8, true);
  for (let i = 0; i < 9; i++) {
    if (!isFunction[8][i]) setFunc(modules, isFunction, 8, i, false);
    if (!isFunction[i][8]) setFunc(modules, isFunction, i, 8, false);
  }
  for (let i = 0; i < 8; i++) {
    if (!isFunction[8][size - 1 - i]) setFunc(modules, isFunction, 8, size - 1 - i, false);
    if (!isFunction[size - 1 - i][8]) setFunc(modules, isFunction, size - 1 - i, 8, false);
  }

  // Version info for >= 7
  if (spec.version >= 7) {
    let rem = spec.version;
    for (let i = 0; i < 12; i++) rem = (rem << 1) ^ ((rem >> 11) * 0x1f25);
    const bits = (spec.version << 12) | rem;
    for (let i = 0; i < 18; i++) {
      const dark = ((bits >> i) & 1) !== 0;
      const a = size - 11 + (i % 3);
      const b = Math.floor(i / 3);
      setFunc(modules, isFunction, a, b, dark);
      setFunc(modules, isFunction, b, a, dark);
    }
  }
}

function drawFormatBits(modules: boolean[][], mask: number): void {
  const size = modules.length;
  // ECC L = 0b01
  const data = (0b01 << 3) | mask;
  let rem = data;
  for (let i = 0; i < 10; i++) rem = (rem << 1) ^ ((rem >> 9) * 0x537);
  const bits = ((data << 10) | rem) ^ 0x5412;

  for (let i = 0; i <= 5; i++) modules[8][i] = ((bits >> i) & 1) !== 0;
  modules[8][7] = ((bits >> 6) & 1) !== 0;
  modules[8][8] = ((bits >> 7) & 1) !== 0;
  modules[7][8] = ((bits >> 8) & 1) !== 0;
  for (let i = 9; i < 15; i++) modules[14 - i][8] = ((bits >> i) & 1) !== 0;

  for (let i = 0; i < 8; i++) modules[8][size - 1 - i] = ((bits >> i) & 1) !== 0;
  for (let i = 8; i < 15; i++) modules[size - 15 + i][8] = ((bits >> i) & 1) !== 0;
  modules[size - 8][8] = true;
}

function placeDataBits(
  modules: boolean[][],
  isFunction: boolean[][],
  codewords: Uint8Array,
): void {
  const size = modules.length;
  let bitIdx = 0;
  const totalBits = codewords.length * 8;
  for (let right = size - 1; right >= 1; right -= 2) {
    if (right === 6) right = 5;
    for (let vert = 0; vert < size; vert++) {
      for (let j = 0; j < 2; j++) {
        const c = right - j;
        const upward = ((right + 1) & 2) === 0;
        const r = upward ? size - 1 - vert : vert;
        if (!isFunction[r][c]) {
          let dark = false;
          if (bitIdx < totalBits) {
            dark = ((codewords[bitIdx >> 3] >> (7 - (bitIdx & 7))) & 1) !== 0;
            bitIdx++;
          }
          modules[r][c] = dark;
        }
      }
    }
  }
}

function maskCondition(mask: number, r: number, c: number): boolean {
  switch (mask) {
    case 0:
      return (r + c) % 2 === 0;
    case 1:
      return r % 2 === 0;
    case 2:
      return c % 3 === 0;
    case 3:
      return (r + c) % 3 === 0;
    case 4:
      return (Math.floor(r / 2) + Math.floor(c / 3)) % 2 === 0;
    case 5:
      return ((r * c) % 2) + ((r * c) % 3) === 0;
    case 6:
      return (((r * c) % 2) + ((r * c) % 3)) % 2 === 0;
    default:
      return (((r + c) % 2) + ((r * c) % 3)) % 2 === 0;
  }
}

function applyMask(modules: boolean[][], isFunction: boolean[][], mask: number): void {
  const size = modules.length;
  for (let r = 0; r < size; r++) {
    for (let c = 0; c < size; c++) {
      if (!isFunction[r][c] && maskCondition(mask, r, c)) {
        modules[r][c] = !modules[r][c];
      }
    }
  }
}

function penaltyScore(modules: boolean[][]): number {
  const size = modules.length;
  let score = 0;
  // Rule 1: 5+ consecutive same-color modules in row/col
  for (let r = 0; r < size; r++) {
    let runColor = modules[r][0];
    let runLen = 1;
    for (let c = 1; c < size; c++) {
      if (modules[r][c] === runColor) {
        runLen++;
      } else {
        if (runLen >= 5) score += 3 + (runLen - 5);
        runColor = modules[r][c];
        runLen = 1;
      }
    }
    if (runLen >= 5) score += 3 + (runLen - 5);
  }
  for (let c = 0; c < size; c++) {
    let runColor = modules[0][c];
    let runLen = 1;
    for (let r = 1; r < size; r++) {
      if (modules[r][c] === runColor) {
        runLen++;
      } else {
        if (runLen >= 5) score += 3 + (runLen - 5);
        runColor = modules[r][c];
        runLen = 1;
      }
    }
    if (runLen >= 5) score += 3 + (runLen - 5);
  }
  // Rule 2: 2x2 blocks
  let darkCount = 0;
  for (let r = 0; r < size; r++) {
    for (let c = 0; c < size; c++) {
      if (modules[r][c]) darkCount++;
      if (
        r + 1 < size &&
        c + 1 < size &&
        modules[r][c] === modules[r + 1][c] &&
        modules[r][c] === modules[r][c + 1] &&
        modules[r][c] === modules[r + 1][c + 1]
      ) {
        score += 3;
      }
    }
  }
  // Rule 4: dark ratio deviation from 50%
  const pct = (darkCount * 100) / (size * size);
  score += Math.floor(Math.abs(pct - 50) / 5) * 10;
  return score;
}

export function encodeQrMatrix(text: string): boolean[][] | null {
  if (!text) return null;
  const bytes = new TextEncoder().encode(text);
  const spec = QR_VERSIONS_L.find(
    (v) => v.dataCodewordsPerBlock * v.blocks >= bytes.length + 2,
  );
  if (!spec) return null;

  const dataCw = encodeDataCodewords(bytes, spec);
  const finalCw = buildFinalCodewords(dataCw, spec);
  const { modules, isFunction } = makeGrid(spec.size);
  drawFunctionPatterns(modules, isFunction, spec);
  placeDataBits(modules, isFunction, finalCw);

  let bestMask = 0;
  let bestScore = Number.MAX_SAFE_INTEGER;
  for (let mask = 0; mask < 8; mask++) {
    applyMask(modules, isFunction, mask);
    drawFormatBits(modules, mask);
    const s = penaltyScore(modules);
    if (s < bestScore) {
      bestScore = s;
      bestMask = mask;
    }
    applyMask(modules, isFunction, mask);
  }

  applyMask(modules, isFunction, bestMask);
  drawFormatBits(modules, bestMask);
  return modules;
}

export function matrixToSvgPath(matrix: boolean[][], quietZone = 4): {
  viewBoxSize: number;
  pathD: string;
} {
  const n = matrix.length;
  const parts: string[] = [];
  for (let r = 0; r < n; r++) {
    for (let c = 0; c < n; c++) {
      if (matrix[r][c]) {
        parts.push(`M${c + quietZone},${r + quietZone}h1v1h-1z`);
      }
    }
  }
  return {
    viewBoxSize: n + quietZone * 2,
    pathD: parts.join(''),
  };
}
