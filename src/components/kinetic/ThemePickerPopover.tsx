import React, { useEffect, useRef, useState } from 'react';
import { Check, Palette } from 'lucide-react';
import { APP_THEMES, getAppThemeMeta } from '../../data/kineticConfig';
import type { AppTheme } from '../../ipc/types';

export interface ThemePickerPopoverProps {
  readonly theme: AppTheme;
  readonly onSelectTheme: (theme: AppTheme) => void;
}

export const ThemePickerPopover: React.FC<ThemePickerPopoverProps> = ({
  theme,
  onSelectTheme,
}) => {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const currentMeta = getAppThemeMeta(theme);

  useEffect(() => {
    if (!open) return undefined;
    const onPointerDown = (ev: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(ev.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') {
        setOpen(false);
      }
    };
    document.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [open]);

  return (
    <div ref={rootRef} className="theme-picker-wrap">
      <button
        id="theme-picker-btn"
        type="button"
        className={`btn btn-icon ${open ? 'theme-picker-btn-active' : ''}`}
        onClick={() => setOpen((prev) => !prev)}
        title={`切換介面配色主題（目前：${currentMeta.label}）`}
        aria-expanded={open}
        aria-haspopup="menu"
      >
        <Palette size={15} className="theme-picker-icon" />
      </button>

      {open && (
        <div className="theme-popover" role="menu" aria-label="介面佈景主題選單">
          <div className="theme-popover-header">佈景主題（Sequoia Kinetic 4 色系）</div>
          <div className="theme-popover-list">
            {APP_THEMES.map((item) => {
              const isSelected = item.id === theme;
              return (
                <button
                  key={item.id}
                  type="button"
                  role="menuitemradio"
                  aria-checked={isSelected}
                  className={`theme-popover-item ${isSelected ? 'active' : ''}`}
                  onClick={() => {
                    onSelectTheme(item.id);
                    setOpen(false);
                  }}
                >
                  <span className={`theme-swatch ${item.swatchClass}`} aria-hidden="true" />
                  <span className="theme-popover-text">
                    <span className="theme-popover-title">{item.label}</span>
                    <span className="theme-popover-desc">{item.description}</span>
                  </span>
                  {isSelected && <Check size={14} className="theme-popover-check" />}
                </button>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
};

export default ThemePickerPopover;
