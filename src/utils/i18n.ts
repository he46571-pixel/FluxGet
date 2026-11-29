import { useDownloadStore } from '../stores/useDownloadStore';

export type AppLanguage = 'zh-TW' | 'zh-CN' | 'en';

const DICT = {
  'zh-TW': {
    addDownload: '新增下載',
    addMedia: '影音下載',
    resumeAll: '全部開始',
    pauseAll: '全部暫停',
    viewCard: '卡片',
    viewTable: '表格',
    queueStatus: '任務佇列狀態',
    allTasks: '全部任務',
    activeTasks: '下載與佇列中',
    pausedTasks: '已暫停斷點',
    completedTasks: '已完成項目',
    errorTasks: '異常需處理',
    autoFolders: '自動分類資料夾',
    allCategories: '所有分類',
    catArchive: '壓縮檔案',
    catVideo: '影音串流',
    catApp: '應用程式',
    catDisk: '系統映像 (.iso)',
    catDoc: '文件書籍',
    catAudio: '音樂音訊',
    liveSummary: '即時引擎彙總',
    activeQueue: '進行中佇列',
    activeWorkers: '線程併發數',
    defaultMaxConn: '預設最大線程',
    save: '儲存設定',
    close: '關閉',
  },
  'zh-CN': {
    addDownload: '新建下载',
    addMedia: '影音下载',
    resumeAll: '全部开始',
    pauseAll: '全部暂停',
    viewCard: '卡片',
    viewTable: '表格',
    queueStatus: '任务队列状态',
    allTasks: '全部任务',
    activeTasks: '下载与队列中',
    pausedTasks: '已暂停断点',
    completedTasks: '已完成项目',
    errorTasks: '异常需处理',
    autoFolders: '自动分类文件夹',
    allCategories: '所有分类',
    catArchive: '压缩文件',
    catVideo: '影音流媒体',
    catApp: '应用程序',
    catDisk: '系统镜像 (.iso)',
    catDoc: '文档电子书',
    catAudio: '音乐音频',
    liveSummary: '实时引擎汇总',
    activeQueue: '进行中队列',
    activeWorkers: '并发线程数',
    defaultMaxConn: '默认最大线程',
    save: '保存设置',
    close: '关闭',
  },
  en: {
    addDownload: 'New Task',
    addMedia: 'Media DL',
    resumeAll: 'Start All',
    pauseAll: 'Pause All',
    viewCard: 'Cards',
    viewTable: 'Table',
    queueStatus: 'Queue Status',
    allTasks: 'All Tasks',
    activeTasks: 'Active & Queued',
    pausedTasks: 'Paused',
    completedTasks: 'Completed',
    errorTasks: 'Errors',
    autoFolders: 'Categories',
    allCategories: 'All Files',
    catArchive: 'Archives',
    catVideo: 'Videos',
    catApp: 'Programs',
    catDisk: 'Disk Images',
    catDoc: 'Documents',
    catAudio: 'Audio',
    liveSummary: 'Engine Summary',
    activeQueue: 'Active Tasks',
    activeWorkers: 'Active Threads',
    defaultMaxConn: 'Max Threads',
    save: 'Save Settings',
    close: 'Close',
  },
} as const;

export type I18nKey = keyof (typeof DICT)['zh-TW'];

export function translate(lang: string | undefined, key: I18nKey): string {
  const bucket =
    lang === 'zh-CN' ? DICT['zh-CN'] : lang === 'en' ? DICT.en : DICT['zh-TW'];
  return bucket[key] ?? DICT['zh-TW'][key];
}

export function useT() {
  const lang = useDownloadStore((s) => s.settings?.language);
  return (key: I18nKey) => translate(lang, key);
}
