import type { AutoUploadTarget, Category, ParsedCommandRequest, SmbProfile, WebDavProfile } from '../../../ipc/types';

export type AddModalTab = 'direct' | 'media' | 'batch' | 'grabber';

export type AutoUploadKind = 'inherit' | 'none' | 'webdav' | 'gdrive' | 'smb';

export interface AutoUploadFormState {
  kind: AutoUploadKind;
  profileId: string;
  remoteDir: string;
  smbPath: string;
  smbProfileId: string;
  webdavProfiles: WebDavProfile[];
  smbProfiles: SmbProfile[];
}

export function isGdriveFolderUrl(raw: string): boolean {
  return /^https?:\/\/drive\.google\.com\/drive(?:\/u\/\d+)?\/folders\/[A-Za-z0-9_-]{10,}/i.test(
    raw.trim(),
  );
}

export function looksLikeCommandSnippet(raw: string): boolean {
  return /^\s*(?:curl(?:\.exe)?|invoke-webrequest|iwr|invoke-restmethod|irm)\s+/i.test(raw);
}

export function fallbackParseCommand(raw: string): ParsedCommandRequest | null {
  const trimmed = raw.trim();
  if (!looksLikeCommandSnippet(trimmed)) return null;
  const isPs = /^(?:invoke-webrequest|iwr|invoke-restmethod|irm)\s+/i.test(trimmed);
  const urlMatch = trimmed.match(/['"]?(https?:\/\/[^\s'"]+)['"]?/i);
  if (!urlMatch) return null;

  const headers: Record<string, string> = {};
  let cookie: string | undefined;
  let referer: string | undefined;
  let userAgent: string | undefined;
  let filename: string | undefined;

  if (!isPs) {
    const headerRegex = /(?:-H|--header)\s+(['"])(.*?)\1/gi;
    let m: RegExpExecArray | null;
    while ((m = headerRegex.exec(trimmed)) !== null) {
      const idx = m[2].indexOf(':');
      if (idx <= 0) continue;
      const k = m[2].slice(0, idx).trim();
      const v = m[2].slice(idx + 1).trim();
      const kl = k.toLowerCase();
      if (kl === 'cookie') cookie = v;
      else if (kl === 'referer') referer = v;
      else if (kl === 'user-agent') userAgent = v;
      else headers[k] = v;
    }
    const bMatch = trimmed.match(/(?:-b|--cookie)\s+(['"])(.*?)\1/i);
    if (bMatch && !cookie) cookie = bMatch[2];
    const aMatch = trimmed.match(/(?:-A|--user-agent)\s+(['"])(.*?)\1/i);
    if (aMatch && !userAgent) userAgent = aMatch[2];
    const eMatch = trimmed.match(/(?:-e|--referer)\s+(['"])(.*?)\1/i);
    if (eMatch && !referer) referer = eMatch[2];
    const oMatch = trimmed.match(/(?:-o|--output)\s+(['"]?)([^\s'"]+)\1/i);
    if (oMatch) filename = oMatch[2];
  } else {
    const uaMatch = trimmed.match(/-UserAgent\s+(['"])(.*?)\1/i);
    if (uaMatch) userAgent = uaMatch[2];
    const outMatch = trimmed.match(/-OutFile\s+(['"]?)([^\s'"]+)\1/i);
    if (outMatch) filename = outMatch[2];
    const hdrBlock = trimmed.match(/-Headers\s*@\{([\s\S]*?)\}/i);
    if (hdrBlock) {
      const pairRegex = /['"]([^'"]+)['"]\s*=\s*['"]([^'"]*)['"]/g;
      let pm: RegExpExecArray | null;
      while ((pm = pairRegex.exec(hdrBlock[1])) !== null) {
        const k = pm[1].trim();
        const v = pm[2];
        const kl = k.toLowerCase();
        if (kl === 'cookie') cookie = v;
        else if (kl === 'referer') referer = v;
        else if (kl === 'user-agent') userAgent = v;
        else headers[k] = v;
      }
    }
  }

  return {
    kind: isPs ? 'powershell' : 'curl',
    url: urlMatch[1],
    method: 'GET',
    headers,
    cookie: cookie ?? null,
    referer: referer ?? null,
    userAgent: userAgent ?? null,
    filename: filename ?? null,
    insecureTls: /\s(?:-k|--insecure|-SkipCertificateCheck)\b/i.test(trimmed),
  };
}

export function expandBatchLines(rawText: string): string[] {
  const out: string[] = [];
  const lines = rawText
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l.startsWith('http://') || l.startsWith('https://'));

  for (const line of lines) {
    const match = line.match(/^(.*)\[(\d+)-(\d+)\](.*)$/);
    if (!match) {
      out.push(line);
      continue;
    }
    const [, prefix, startStr, endStr, suffix] = match;
    const startNum = parseInt(startStr, 10);
    const endNum = parseInt(endStr, 10);
    const padLen = Math.max(startStr.length, endStr.length);
    if (Number.isNaN(startNum) || Number.isNaN(endNum) || endNum < startNum || endNum - startNum > 200) {
      out.push(line);
      continue;
    }
    for (let i = startNum; i <= endNum; i++) {
      out.push(`${prefix}${String(i).padStart(padLen, '0')}${suffix}`);
    }
  }
  return Array.from(new Set(out));
}

export function formatDuration(secs: number | null): string {
  if (!secs || secs <= 0) return '未知片長';
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = secs % 60;
  if (h > 0) return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  return `${m}:${String(s).padStart(2, '0')}`;
}

export function buildAutoUploadOverride(state: AutoUploadFormState): AutoUploadTarget | undefined {
  if (state.kind === 'inherit') return undefined;
  if (state.kind === 'none') return { kind: 'none' };
  return {
    kind: state.kind,
    profileId:
      state.kind === 'webdav'
        ? state.profileId.trim()
        : state.kind === 'smb'
          ? state.smbProfileId.trim()
          : '',
    remoteDir:
      state.kind === 'webdav' || state.kind === 'gdrive'
        ? state.remoteDir.trim()
        : '',
    smbPath: state.kind === 'smb' ? state.smbPath.trim() : '',
  };
}

export interface SharedHeaderFields {
  cookie: string;
  referer: string;
  userAgent: string;
  extraHeaders: Record<string, string>;
}

export function buildRequestHeaders(fields: SharedHeaderFields): Record<string, string> {
  const headers: Record<string, string> = { ...fields.extraHeaders };
  if (fields.cookie.trim()) headers['Cookie'] = fields.cookie.trim();
  if (fields.referer.trim()) headers['Referer'] = fields.referer.trim();
  if (fields.userAgent.trim()) headers['User-Agent'] = fields.userAgent.trim();
  return headers;
}

export type DirectTabCategory = Category;
