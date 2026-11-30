import React, { useEffect, useState } from 'react';
import { Edit2, Globe, Loader2, Plus, ShieldCheck, Trash2 } from 'lucide-react';
import type { SiteProfile } from '../../../ipc/types';
import { useDownloadStore } from '../../../stores/useDownloadStore';

interface SiteProfilesSectionProps {
  inTauri: boolean;
}

const EMPTY_SITE_PROFILE: SiteProfile = {
  id: '',
  name: '',
  domainPattern: '',
  headers: {},
  cookie: '',
  userAgent: '',
  referer: '',
  maxConnections: null,
  enabled: true,
  updatedAtMs: 0,
};

export const SiteProfilesSection: React.FC<SiteProfilesSectionProps> = ({ inTauri }) => {
  const siteProfiles = useDownloadStore((s) => s.siteProfiles);
  const refreshSiteProfiles = useDownloadStore((s) => s.refreshSiteProfiles);
  const saveSiteProfile = useDownloadStore((s) => s.saveSiteProfile);
  const deleteSiteProfile = useDownloadStore((s) => s.deleteSiteProfile);
  const showToast = useDownloadStore((s) => s.showToast);

  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState<SiteProfile>(EMPTY_SITE_PROFILE);
  const [headerKey, setHeaderKey] = useState('');
  const [headerVal, setHeaderVal] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (inTauri) {
      void refreshSiteProfiles().catch(() => {});
    }
  }, [inTauri, refreshSiteProfiles]);

  const handleStartNew = () => {
    setDraft({ ...EMPTY_SITE_PROFILE, id: `sp_${Date.now()}` });
    setHeaderKey('');
    setHeaderVal('');
    setError(null);
    setEditing(true);
  };

  const handleEdit = (profile: SiteProfile) => {
    setDraft({
      ...profile,
      headers: { ...(profile.headers ?? {}) },
    });
    setHeaderKey('');
    setHeaderVal('');
    setError(null);
    setEditing(true);
  };

  const handleSave = async () => {
    if (!draft.domainPattern.trim()) {
      setError('請輸入網域比對規則（例如 *.example.com）');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const payload: SiteProfile = {
        ...draft,
        id: draft.id || `sp_${Date.now()}`,
        name: draft.name.trim() || draft.domainPattern.trim(),
        domainPattern: draft.domainPattern.trim(),
        updatedAtMs: Date.now(),
      };
      await saveSiteProfile(payload);
      setEditing(false);
      showToast(`已儲存站點認證設定檔「${payload.name}」（DPAPI 加密）`, 'success');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleDelete = async (profile: SiteProfile) => {
    setBusy(true);
    setError(null);
    try {
      await deleteSiteProfile(profile.id);
      if (editing && draft.id === profile.id) {
        setEditing(false);
      }
      showToast(`已刪除站點設定檔「${profile.name}」`, 'info');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleToggleEnabled = async (profile: SiteProfile) => {
    try {
      await saveSiteProfile({ ...profile, enabled: !profile.enabled, updatedAtMs: Date.now() });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '8px' }}>
      <div className="panel-box-header">
        <span style={{ display: 'inline-flex', alignItems: 'center', gap: '6px' }}>
          <Globe size={13} />
          <span>站點認證與預設標頭設定檔 (Site Profiles · DPAPI 加密儲存)</span>
        </span>
        {inTauri && (
          <button
            type="button"
            className="btn"
            style={{ height: '26px', fontSize: '11.5px' }}
            onClick={handleStartNew}
          >
            <Plus size={12} /> 新增站點規則
          </button>
        )}
      </div>

      {!inTauri && (
        <div style={{ color: 'var(--text-muted)', fontSize: '11.5px' }}>
          站點認證設定檔與 DPAPI 憑證加密僅支援於 FluxGet 桌面版管理。
        </div>
      )}

      {error && <div style={{ color: 'var(--status-danger)', fontSize: '11.5px' }}>{error}</div>}

      {inTauri && siteProfiles.length === 0 && !editing && (
        <div style={{ color: 'var(--text-muted)', fontSize: '11.5px' }}>
          尚未建立站點認證設定檔。可依網域（如 <code>*.pixiv.net, dl.example.com</code>）自動注入 Cookie、Referer、User-Agent、自訂 Header 與線程數上限。
        </div>
      )}

      {siteProfiles.length > 0 && (
        <div style={{ display: 'grid', gap: '6px' }}>
          {siteProfiles.map((sp) => (
            <div
              key={sp.id}
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: '8px',
                padding: '7px 10px',
                borderRadius: '7px',
                background: 'var(--bg-sidebar)',
                border: '1px solid var(--border-subtle)',
              }}
            >
              <div style={{ display: 'flex', alignItems: 'center', gap: '8px', minWidth: 0, flex: 1 }}>
                <input
                  type="checkbox"
                  checked={sp.enabled}
                  onChange={() => void handleToggleEnabled(sp)}
                  title="啟用／停用此站點設定檔"
                />
                <div style={{ minWidth: 0, flex: 1 }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexWrap: 'wrap' }}>
                    <strong style={{ fontSize: '12.5px' }}>{sp.name}</strong>
                    <span className="badge badge-accent mono">{sp.domainPattern}</span>
                    {sp.maxConnections ? (
                      <span className="badge">{sp.maxConnections} 線程</span>
                    ) : null}
                    {sp.cookie && (
                      <span className="badge badge-success">
                        <ShieldCheck size={10} /> Cookie
                      </span>
                    )}
                    {Object.keys(sp.headers ?? {}).length > 0 && (
                      <span className="badge">
                        +{Object.keys(sp.headers).length} Header
                      </span>
                    )}
                  </div>
                </div>
              </div>

              <div style={{ display: 'flex', alignItems: 'center', gap: '4px', flexShrink: 0 }}>
                <button
                  type="button"
                  className="btn btn-icon"
                  style={{ width: '26px', height: '26px' }}
                  title="編輯"
                  onClick={() => handleEdit(sp)}
                >
                  <Edit2 size={12} />
                </button>
                <button
                  type="button"
                  className="btn btn-icon btn-danger-soft"
                  style={{ width: '26px', height: '26px' }}
                  title="刪除"
                  disabled={busy}
                  onClick={() => void handleDelete(sp)}
                >
                  <Trash2 size={12} />
                </button>
              </div>
            </div>
          ))}
        </div>
      )}

      {editing && (
        <div
          style={{
            display: 'grid',
            gap: '8px',
            padding: '10px',
            borderRadius: '8px',
            background: 'var(--bg-sidebar)',
            border: '1px solid var(--border-strong)',
          }}
        >
          <div className="form-row-2">
            <div className="form-field" style={{ marginBottom: 0 }}>
              <label>設定檔名稱</label>
              <input
                type="text"
                className="input-control"
                placeholder="例如：公司內部鏡像 / 會員站"
                value={draft.name}
                onChange={(e) => setDraft({ ...draft, name: e.target.value })}
              />
            </div>
            <div className="form-field" style={{ marginBottom: 0 }}>
              <label>網域比對規則 (逗號分隔，支援 *.)</label>
              <input
                type="text"
                className="input-control mono"
                placeholder="*.example.com, cdn.example.org"
                value={draft.domainPattern}
                onChange={(e) => setDraft({ ...draft, domainPattern: e.target.value })}
              />
            </div>
          </div>

          <div className="form-row-2">
            <div className="form-field" style={{ marginBottom: 0 }}>
              <label>Referer (選填)</label>
              <input
                type="text"
                className="input-control mono"
                placeholder="https://example.com/"
                value={draft.referer}
                onChange={(e) => setDraft({ ...draft, referer: e.target.value })}
              />
            </div>
            <div className="form-field" style={{ marginBottom: 0 }}>
              <label>預設最大線程數 (選填，留空依全域)</label>
              <input
                type="number"
                min={1}
                max={64}
                className="input-control num-tabular"
                placeholder="例如 8"
                value={draft.maxConnections ?? ''}
                onChange={(e) => {
                  const v = e.target.value.trim();
                  setDraft({
                    ...draft,
                    maxConnections: v === '' ? null : Math.max(1, Math.min(64, Number(v))),
                  });
                }}
              />
            </div>
          </div>

          <div className="form-field" style={{ marginBottom: 0 }}>
            <label>Cookie (DPAPI 加密儲存)</label>
            <input
              type="password"
              className="input-control mono"
              placeholder="session=..."
              value={draft.cookie}
              onChange={(e) => setDraft({ ...draft, cookie: e.target.value })}
            />
          </div>

          <div className="form-field" style={{ marginBottom: 0 }}>
            <label>User-Agent (選填)</label>
            <input
              type="text"
              className="input-control mono"
              placeholder="Mozilla/5.0 ..."
              value={draft.userAgent}
              onChange={(e) => setDraft({ ...draft, userAgent: e.target.value })}
            />
          </div>

          <div className="form-field" style={{ marginBottom: 0 }}>
            <label>自訂 HTTP Headers (DPAPI 加密儲存)</label>
            {Object.entries(draft.headers).map(([k, v]) => (
              <div
                key={k}
                style={{
                  display: 'grid',
                  gridTemplateColumns: '0.8fr 1.2fr 28px',
                  gap: '6px',
                  alignItems: 'center',
                }}
              >
                <input
                  type="text"
                  className="input-control mono"
                  style={{ minHeight: '28px', padding: '3px 7px', fontSize: '11.5px' }}
                  value={k}
                  readOnly
                />
                <input
                  type="text"
                  className="input-control mono"
                  style={{ minHeight: '28px', padding: '3px 7px', fontSize: '11.5px' }}
                  value={v}
                  onChange={(e) =>
                    setDraft({
                      ...draft,
                      headers: { ...draft.headers, [k]: e.target.value },
                    })
                  }
                />
                <button
                  type="button"
                  className="btn btn-icon btn-danger-soft"
                  style={{ width: '28px', height: '28px' }}
                  onClick={() => {
                    const next = { ...draft.headers };
                    delete next[k];
                    setDraft({ ...draft, headers: next });
                  }}
                >
                  <Trash2 size={12} />
                </button>
              </div>
            ))}
            <div style={{ display: 'grid', gridTemplateColumns: '0.8fr 1.2fr auto', gap: '6px' }}>
              <input
                type="text"
                className="input-control mono"
                style={{ minHeight: '28px', padding: '3px 7px', fontSize: '11.5px' }}
                placeholder="Header Key"
                value={headerKey}
                onChange={(e) => setHeaderKey(e.target.value)}
              />
              <input
                type="text"
                className="input-control mono"
                style={{ minHeight: '28px', padding: '3px 7px', fontSize: '11.5px' }}
                placeholder="Header Value"
                value={headerVal}
                onChange={(e) => setHeaderVal(e.target.value)}
              />
              <button
                type="button"
                className="btn"
                style={{ height: '28px', fontSize: '11.5px' }}
                disabled={!headerKey.trim()}
                onClick={() => {
                  const k = headerKey.trim();
                  if (!k) return;
                  setDraft({ ...draft, headers: { ...draft.headers, [k]: headerVal } });
                  setHeaderKey('');
                  setHeaderVal('');
                }}
              >
                + 加入
              </button>
            </div>
          </div>

          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
            <label style={{ display: 'flex', alignItems: 'center', gap: '6px', cursor: 'pointer', margin: 0 }}>
              <input
                type="checkbox"
                checked={draft.enabled}
                onChange={(e) => setDraft({ ...draft, enabled: e.target.checked })}
              />
              啟用此站點設定檔
            </label>
            <div style={{ display: 'flex', gap: '6px' }}>
              <button type="button" className="btn" onClick={() => setEditing(false)}>
                取消
              </button>
              <button
                type="button"
                className="btn btn-primary"
                disabled={busy || !draft.domainPattern.trim()}
                onClick={() => void handleSave()}
              >
                {busy ? <Loader2 size={12} /> : null}
                儲存站點設定
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
