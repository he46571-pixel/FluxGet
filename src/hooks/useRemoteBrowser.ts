import { useCallback, useEffect, useRef, useState } from 'react';
import { fluxClient } from '../ipc/client';
import type {
  RemoteBrowseItem,
  RemoteBrowseQuery,
  RemoteBrowseResult,
  RemoteMatchMode,
  RemoteSearchScope,
  RemoteSortDir,
  RemoteSortField,
  RemoteTargetKind,
} from '../ipc/types';

export interface RemoteBrowserFilterState {
  targetKind: RemoteTargetKind;
  profileId?: string | null;
  folderIdOrPath: string;
  sortBy: RemoteSortField;
  sortDir: RemoteSortDir;
  foldersFirst: boolean;
  searchQuery: string;
  searchScope: RemoteSearchScope;
  matchMode: RemoteMatchMode;
  extFilters: string[];
  onlyFolders: boolean;
  minSizeBytes: number | null;
  maxSizeBytes: number | null;
  modifiedAfterMs: number | null;
  modifiedBeforeMs: number | null;
  pageSize: number;
}

export interface UseRemoteBrowserOptions {
  targetKind: RemoteTargetKind;
  profileId?: string | null;
  initialPath?: string;
  onlyFolders?: boolean;
  pageSize?: number;
  defaultSortBy?: RemoteSortField;
  defaultSortDir?: RemoteSortDir;
  autoLoad?: boolean;
}

const MAX_LOAD_ALL_PAGES = 20;

function mergeUniqueItems(
  prev: RemoteBrowseItem[],
  incoming: RemoteBrowseItem[],
): RemoteBrowseItem[] {
  const seen = new Set(prev.map((it) => it.id || it.path));
  const next = [...prev];
  for (const item of incoming) {
    const key = item.id || item.path;
    if (!seen.has(key)) {
      seen.add(key);
      next.push(item);
    }
  }
  return next;
}

function buildInitialState(opts: UseRemoteBrowserOptions): RemoteBrowserFilterState {
  return {
    targetKind: opts.targetKind,
    profileId: opts.profileId ?? null,
    folderIdOrPath: opts.initialPath ?? '',
    sortBy: opts.defaultSortBy ?? 'name',
    sortDir: opts.defaultSortDir ?? 'asc',
    foldersFirst: true,
    searchQuery: '',
    searchScope: 'currentDir',
    matchMode: 'contains',
    extFilters: [],
    onlyFolders: opts.onlyFolders ?? false,
    minSizeBytes: null,
    maxSizeBytes: null,
    modifiedAfterMs: null,
    modifiedBeforeMs: null,
    pageSize: opts.pageSize ?? 100,
  };
}

export function useRemoteBrowser(options: UseRemoteBrowserOptions) {
  const [query, setQuery] = useState<RemoteBrowserFilterState>(() => buildInitialState(options));
  const queryRef = useRef<RemoteBrowserFilterState>(query);

  useEffect(() => {
    queryRef.current = query;
  }, [query]);

  const [items, setItems] = useState<RemoteBrowseItem[]>([]);
  const [currentPath, setCurrentPath] = useState<string>(options.initialPath ?? '');
  const [currentLabel, setCurrentLabel] = useState<string>(options.initialPath || '/');
  const [parentPath, setParentPath] = useState<string | null>(null);
  const [canGoUp, setCanGoUp] = useState<boolean>(false);
  const [totalMatched, setTotalMatched] = useState<number>(0);
  const [nextPageToken, setNextPageToken] = useState<string | null>(null);
  const [hasMore, setHasMore] = useState<boolean>(false);
  const [fromCache, setFromCache] = useState<boolean>(false);
  const [cachedAtMs, setCachedAtMs] = useState<number | null>(null);
  const [truncated, setTruncated] = useState<boolean>(false);

  const [loading, setLoading] = useState<boolean>(false);
  const [loadingMore, setLoadingMore] = useState<boolean>(false);
  const [loadingAll, setLoadingAll] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);

  const reqGenRef = useRef<number>(0);

  const toRpcQuery = useCallback(
    (
      st: RemoteBrowserFilterState,
      pageToken: string | null,
      forceRefresh: boolean,
    ): RemoteBrowseQuery => ({
      targetKind: st.targetKind,
      profileId: st.profileId ?? null,
      folderIdOrPath: st.folderIdOrPath,
      sortBy: st.sortBy,
      sortDir: st.sortDir,
      foldersFirst: st.foldersFirst,
      searchQuery: st.searchQuery.trim() ? st.searchQuery.trim() : null,
      searchScope: st.searchScope,
      matchMode: st.matchMode,
      extFilters: st.extFilters,
      onlyFolders: st.onlyFolders,
      minSizeBytes: st.minSizeBytes,
      maxSizeBytes: st.maxSizeBytes,
      modifiedAfterMs: st.modifiedAfterMs,
      modifiedBeforeMs: st.modifiedBeforeMs,
      pageToken,
      pageSize: st.pageSize,
      forceRefresh,
    }),
    [],
  );

  const applyInitialResult = useCallback((res: RemoteBrowseResult) => {
    setItems(res.items);
    setCurrentPath(res.currentPath);
    setCurrentLabel(res.currentLabel);
    setParentPath(res.parentPath ?? null);
    setCanGoUp(res.canGoUp);
    setTotalMatched(res.totalMatched);
    setNextPageToken(res.nextPageToken ?? null);
    setHasMore(res.hasMore);
    setFromCache(res.fromCache);
    setCachedAtMs(res.cachedAtMs ?? null);
    setTruncated(Boolean(res.truncated));
  }, []);

  const loadInitial = useCallback(
    async (forceRefresh = false, override?: Partial<RemoteBrowserFilterState>) => {
      const gen = ++reqGenRef.current;
      const merged: RemoteBrowserFilterState = override
        ? { ...queryRef.current, ...override }
        : queryRef.current;
      if (override) {
        queryRef.current = merged;
        setQuery(merged);
      }
      setLoading(true);
      setLoadingMore(false);
      setLoadingAll(false);
      setError(null);
      try {
        const res = await fluxClient.remoteBrowse(toRpcQuery(merged, null, forceRefresh));
        if (reqGenRef.current !== gen) return null;
        applyInitialResult(res);
        return res;
      } catch (err) {
        if (reqGenRef.current !== gen) return null;
        setError(err instanceof Error ? err.message : String(err));
        return null;
      } finally {
        if (reqGenRef.current === gen) {
          setLoading(false);
        }
      }
    },
    [applyInitialResult, toRpcQuery],
  );

  const loadMore = useCallback(async () => {
    if (!hasMore || !nextPageToken || loading || loadingMore) return null;
    const gen = reqGenRef.current;
    setLoadingMore(true);
    setError(null);
    try {
      const res = await fluxClient.remoteBrowse(toRpcQuery(queryRef.current, nextPageToken, false));
      if (reqGenRef.current !== gen) return null;
      setItems((prev) => mergeUniqueItems(prev, res.items));
      setTotalMatched((prev) => Math.max(prev, res.totalMatched));
      setNextPageToken(res.nextPageToken ?? null);
      setHasMore(res.hasMore);
      setTruncated((prev) => prev || Boolean(res.truncated));
      return res;
    } catch (err) {
      if (reqGenRef.current !== gen) return null;
      setError(err instanceof Error ? err.message : String(err));
      return null;
    } finally {
      if (reqGenRef.current === gen) {
        setLoadingMore(false);
      }
    }
  }, [hasMore, loading, loadingMore, nextPageToken, toRpcQuery]);

  const loadAll = useCallback(async () => {
    if (!hasMore || !nextPageToken || loading || loadingAll) return;
    const gen = reqGenRef.current;
    setLoadingAll(true);
    setLoadingMore(true);
    setError(null);
    let token: string | null | undefined = nextPageToken;
    let pages = 0;
    try {
      while (token && pages < MAX_LOAD_ALL_PAGES && reqGenRef.current === gen) {
        const res = await fluxClient.remoteBrowse(toRpcQuery(queryRef.current, token, false));
        if (reqGenRef.current !== gen) return;
        setItems((prev) => mergeUniqueItems(prev, res.items));
        setTotalMatched((prev) => Math.max(prev, res.totalMatched));
        token = res.hasMore ? res.nextPageToken : null;
        setNextPageToken(token ?? null);
        setHasMore(Boolean(token));
        setTruncated((prev) => prev || Boolean(res.truncated));
        pages += 1;
      }
    } catch (err) {
      if (reqGenRef.current === gen) {
        setError(err instanceof Error ? err.message : String(err));
      }
    } finally {
      if (reqGenRef.current === gen) {
        setLoadingMore(false);
        setLoadingAll(false);
      }
    }
  }, [hasMore, loading, loadingAll, nextPageToken, toRpcQuery]);

  const navigateTo = useCallback(
    async (folderIdOrPath: string, clearSearch = true) => {
      const patch: Partial<RemoteBrowserFilterState> = { folderIdOrPath };
      if (clearSearch && queryRef.current.searchScope === 'currentDir') {
        patch.searchQuery = '';
      }
      return loadInitial(false, patch);
    },
    [loadInitial],
  );

  const setQueryPatch = useCallback(
    (patch: Partial<RemoteBrowserFilterState>, autoReload = true) => {
      const next: RemoteBrowserFilterState = { ...queryRef.current, ...patch };
      queryRef.current = next;
      setQuery(next);
      if (autoReload) {
        void loadInitial(false, next);
      }
    },
    [loadInitial],
  );

  const resetFilters = useCallback(
    (autoReload = true) => {
      const next: RemoteBrowserFilterState = {
        ...queryRef.current,
        searchQuery: '',
        searchScope: 'currentDir',
        matchMode: 'contains',
        extFilters: [],
        minSizeBytes: null,
        maxSizeBytes: null,
        modifiedAfterMs: null,
        modifiedBeforeMs: null,
      };
      queryRef.current = next;
      setQuery(next);
      if (autoReload) {
        void loadInitial(false, next);
      }
    },
    [loadInitial],
  );

  const cancelPending = useCallback(() => {
    reqGenRef.current += 1;
    setLoading(false);
    setLoadingMore(false);
    setLoadingAll(false);
  }, []);

  useEffect(() => {
    setQuery((prev) => {
      const next: RemoteBrowserFilterState = {
        ...prev,
        targetKind: options.targetKind,
        profileId: options.profileId ?? null,
        onlyFolders: options.onlyFolders ?? prev.onlyFolders,
      };
      queryRef.current = next;
      return next;
    });
  }, [options.targetKind, options.profileId, options.onlyFolders]);

  useEffect(() => {
    if (options.autoLoad) {
      void loadInitial(false);
    }
    return () => {
      reqGenRef.current += 1;
    };
  }, [options.autoLoad, loadInitial]);

  return {
    query,
    items,
    currentPath,
    currentLabel,
    parentPath,
    canGoUp,
    totalMatched,
    nextPageToken,
    hasMore,
    fromCache,
    cachedAtMs,
    truncated,
    loading,
    loadingMore,
    loadingAll,
    error,
    setError,
    setItems,
    loadInitial,
    loadMore,
    loadAll,
    navigateTo,
    setQueryPatch,
    resetFilters,
    cancelPending,
  };
}
