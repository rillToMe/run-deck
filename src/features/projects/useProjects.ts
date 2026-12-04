import { useCallback, useEffect, useRef, useState } from "react";
import { subscribeProjectChanges } from "../../services/projectEvents";
import {
  createProject,
  listProjects,
  removeProject,
  selectProject,
  updateProject,
  type ProjectDraft,
  type ProjectSummary,
} from "../../services/tauri";
import { projectErrorMessage } from "./projectErrors";

type LoadState = "loading" | "ready" | "error";

export function useProjects() {
  const [projects, setProjects] = useState<ProjectSummary[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [loaded, setLoaded] = useState<ProjectDraft | null>(null);
  const [listState, setListState] = useState<LoadState>("loading");
  const [projectState, setProjectState] = useState<LoadState>("ready");
  const [listError, setListError] = useState<string | null>(null);
  const [projectError, setProjectError] = useState<string | null>(null);
  const [listRevision, setListRevision] = useState(0);
  const [projectRevision, setProjectRevision] = useState(0);
  const [updatesState, setUpdatesState] = useState<LoadState>("loading");
  const [subscriptionRevision, setSubscriptionRevision] = useState(0);
  const [busy, setBusy] = useState(false);
  const mounted = useRef(false);
  const mutation = useRef(false);
  const deferredRefresh = useRef(false);

  const refresh = useCallback(() => {
    if (mutation.current) {
      deferredRefresh.current = true;
      return;
    }
    setListRevision((current) => current + 1);
    setProjectRevision((current) => current + 1);
  }, []);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  useEffect(() => {
    setUpdatesState("loading");
    return subscribeProjectChanges({
      onReady: () => {
        setUpdatesState("ready");
        refresh();
      },
      onChange: () => {
        setUpdatesState("ready");
        refresh();
      },
      onError: () => {
        setUpdatesState("error");
      },
    });
  }, [refresh, subscriptionRevision]);

  useEffect(() => {
    let ignore = false;
    setListState("loading");
    setListError(null);
    listProjects()
      .then((result) => {
        if (ignore) return;
        setProjects(result);
        setSelectedId((current) =>
          result.some((item) => item.id === current)
            ? current
            : (result[0]?.id ?? null),
        );
        setListState("ready");
      })
      .catch((error: unknown) => {
        if (ignore) return;
        setListError(projectErrorMessage(error));
        setListState("error");
      });
    return () => {
      ignore = true;
    };
  }, [listRevision]);

  useEffect(() => {
    let ignore = false;
    setProjectError(null);
    if (selectedId === null) {
      setLoaded(null);
      setProjectState("ready");
      return;
    }
    setProjectState("loading");
    selectProject(selectedId)
      .then((configuration) => {
        if (ignore) return;
        setLoaded(configuration.project);
        setProjectState("ready");
      })
      .catch((error: unknown) => {
        if (ignore) return;
        setProjectError(projectErrorMessage(error));
        setProjectState("error");
      });
    return () => {
      ignore = true;
    };
  }, [selectedId, projectRevision]);

  async function save(draft: ProjectDraft, create: boolean) {
    if (mutation.current)
      throw new Error("A project operation is already running");
    mutation.current = true;
    setBusy(true);
    try {
      const summary = await (create
        ? createProject(draft)
        : updateProject(draft));
      if (!mounted.current) return;
      setProjects((current) =>
        [...current.filter((item) => item.id !== summary.id), summary].sort(
          (left, right) => left.name.localeCompare(right.name),
        ),
      );
      setSelectedId(summary.id);
      setProjectState("loading");
      setProjectRevision((current) => current + 1);
    } finally {
      mutation.current = false;
      if (mounted.current) {
        setBusy(false);
        if (deferredRefresh.current) {
          deferredRefresh.current = false;
          refresh();
        }
      }
    }
  }

  async function remove(id: string) {
    if (mutation.current)
      throw new Error("A project operation is already running");
    mutation.current = true;
    setBusy(true);
    try {
      await removeProject(id);
      if (!mounted.current) return;
      const remaining = projects.filter((item) => item.id !== id);
      setProjects(remaining);
      setSelectedId((current) =>
        current === id ? (remaining[0]?.id ?? null) : current,
      );
    } finally {
      mutation.current = false;
      if (mounted.current) {
        setBusy(false);
        if (deferredRefresh.current) {
          deferredRefresh.current = false;
          refresh();
        }
      }
    }
  }

  return {
    projects,
    selectedId,
    project: loaded?.id === selectedId ? loaded : null,
    listState,
    projectState,
    listError,
    projectError,
    busy,
    updatesState,
    reconnectUpdates: () => setSubscriptionRevision((current) => current + 1),
    select: setSelectedId,
    save,
    remove,
    refresh,
  };
}

export type ProjectWorkspace = ReturnType<typeof useProjects>;
