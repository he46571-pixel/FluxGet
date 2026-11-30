import React from 'react';
import { FolderOpen } from 'lucide-react';
import { isTauriRuntime } from '../../../ipc/client';

interface BatchImportTabProps {
  batchText: string;
  setBatchText: (val: string) => void;
  expandedBatchUrls: string[];
  saveDir: string;
  setSaveDir: (val: string) => void;
  batchThreads: number;
  setBatchThreads: (val: number) => void;
  onPickSaveDir: () => Promise<void>;
}

export const BatchImportTab: React.FC<BatchImportTabProps> = ({
  batchText,
  setBatchText,
  expandedBatchUrls,
  saveDir,
  setSaveDir,
  batchThreads,
  setBatchThreads,
  onPickSaveDir,
}) => {
  const inTauri = isTauriRuntime();

  return (
    <>
      <div className="alert-banner info">
        <span>
          每行貼上一個下載網址，或使用數字通配符例如{' '}
          <span className="mono">https://cdn.example.com/data_[01-12].zip</span>{' '}
          自動展開成連續任務。
        </span>
      </div>

      <div className="form-field">
        <label>
          <span>批次下載網址清單</span>
          <span className="badge badge-accent num-tabular">
            共辨識 {expandedBatchUrls.length} 個有效連結
          </span>
        </label>
        <textarea
          rows={7}
          autoFocus
          placeholder={'https://example.com/part_01.zip\nhttps://example.com/part_[02-05].zip'}
          value={batchText}
          onChange={(e) => setBatchText(e.target.value)}
          className="textarea-control mono"
        />
      </div>

      <div className="form-row-2">
        <div className="form-field">
          <label>儲存目錄</label>
          <div style={{ display: 'flex', gap: '6px' }}>
            <input
              type="text"
              value={saveDir}
              onChange={(e) => setSaveDir(e.target.value)}
              className="input-control mono"
            />
            {inTauri && (
              <button type="button" className="btn" onClick={() => void onPickSaveDir()}>
                <FolderOpen size={14} />
              </button>
            )}
          </div>
        </div>
        <div className="form-field">
          <label>單任務最大線程數 ({batchThreads})</label>
          <input
            type="range"
            min={1}
            max={64}
            value={batchThreads}
            onChange={(e) => setBatchThreads(Number(e.target.value))}
            className="range-slider"
          />
        </div>
      </div>
    </>
  );
};
