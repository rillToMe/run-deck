import { useEffect, useState } from "react";
import {
  FolderOpen,
  History,
  LayoutDashboard,
  PanelLeftClose,
  PanelLeftOpen,
  Server,
  Settings,
  Stethoscope,
  TerminalSquare,
} from "lucide-react";
import { Button, IconButton, Tooltip } from "../ui";

export type WorkspaceView = "dashboard" | "projects" | "services" | "logs";

export const viewLabels: Record<WorkspaceView, string> = {
  dashboard: "Dashboard",
  projects: "Projects",
  services: "Services",
  logs: "Logs",
};

interface SidebarProps {
  view: WorkspaceView;
  onNavigate: (view: WorkspaceView) => void;
  disabled: boolean;
}

export function Sidebar({ view, onNavigate, disabled }: SidebarProps) {
  const [collapsed, setCollapsed] = useState(
    () => window.matchMedia("(max-width: 720px)").matches,
  );
  useEffect(() => {
    const media = window.matchMedia("(max-width: 720px)");
    const change = (event: MediaQueryListEvent) => setCollapsed(event.matches);
    media.addEventListener("change", change);
    return () => media.removeEventListener("change", change);
  }, []);
  const destinations = [
    { view: "dashboard" as const, icon: LayoutDashboard },
    { view: "projects" as const, icon: FolderOpen },
    { view: "services" as const, icon: Server },
    { view: "logs" as const, icon: TerminalSquare },
  ];

  return (
    <aside
      className="workspace-sidebar"
      data-collapsed={collapsed}
      aria-label="Workspace sidebar"
    >
      <div className="sidebar-top">
        <div className="sidebar-brand">
          <TerminalSquare aria-hidden="true" />
          <span className="sidebar-label">DevDeck</span>
        </div>
        <IconButton
          label={collapsed ? "Expand navigation" : "Collapse navigation"}
          icon={collapsed ? PanelLeftOpen : PanelLeftClose}
          variant="ghost"
          size="small"
          onClick={() => setCollapsed((current) => !current)}
        />
      </div>
      <nav aria-label="Main navigation" className="sidebar-navigation">
        {destinations.map(({ view: destination, icon: Icon }) => (
          <Tooltip key={destination} content={viewLabels[destination]}>
            <Button
              variant="ghost"
              className="sidebar-link"
              aria-label={viewLabels[destination]}
              aria-current={view === destination ? "page" : undefined}
              data-active={view === destination || undefined}
              disabled={disabled}
              onClick={() => onNavigate(destination)}
            >
              <Icon aria-hidden="true" />
              <span className="sidebar-label">{viewLabels[destination]}</span>
            </Button>
          </Tooltip>
        ))}
        <div className="sidebar-later">
          <p className="sidebar-label workspace-help">More tools</p>
          {[
            { label: "Execution history", icon: History },
            { label: "Diagnostics", icon: Stethoscope },
            { label: "Settings", icon: Settings },
          ].map(({ label, icon: Icon }) => (
            <Button
              key={label}
              variant="ghost"
              className="sidebar-link"
              aria-label={label}
              disabled
              title={`${label} is not available yet.`}
            >
              <Icon aria-hidden="true" />
              <span className="sidebar-label">{label}</span>
            </Button>
          ))}
        </div>
      </nav>
      <div className="sidebar-footer">
        <FolderOpen aria-hidden="true" />
        <span className="sidebar-label">Local workspace</span>
      </div>
    </aside>
  );
}
