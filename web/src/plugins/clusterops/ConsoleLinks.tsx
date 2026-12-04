import { useQuery } from "@tanstack/react-query";
import { NavLink } from "react-router";
import { areasQuery } from "./api";

const pages = [
  { path: "/clusterops", label: "Overview" },
  { path: "/clusterops/servers", label: "Servers" },
  { path: "/clusterops/spaces", label: "Spaces" },
  { path: "/clusterops/sessions", label: "Fine-tuning sessions" },
  { path: "/clusterops/storage", label: "Storage" },
  { path: "/clusterops/serving", label: "Model serving" },
  { path: "/clusterops/models", label: "Model files" },
  { path: "/clusterops/alerts", label: "Alerts" },
  { path: "/clusterops/problems", label: "Fix a problem" },
  { path: "/clusterops/runbooks", label: "Runbooks" },
  { path: "/clusterops/history", label: "Change history" },
];

export function PracticeBar() {
  const areas = useQuery(areasQuery);
  if (areas.data?.dry_run_only !== true) {
    return null;
  }
  return (
    <p
      role="note"
      aria-label="Console practice mode"
      className="rounded-box border border-line bg-info-bg px-4 py-3 text-sm text-info"
    >
      <strong>Console practice mode (console actions only):</strong> nothing is
      sent to the cluster. Every console change is checked and recorded only, so
      downloads, copies, folder checks and serving changes do not happen.
      Fine-tuning, bookings and the queue are not covered: they start real jobs
      on the cluster. To act for real, set dry_run_only = false under
      [clusterops] once the Overview readiness checks pass.
    </p>
  );
}

export function ConsoleLinks() {
  return (
    <>
      <nav
        aria-label="Cluster console"
        className="flex flex-wrap gap-1 border-b border-line pb-2"
      >
        {pages.map((page) => (
          <NavLink
            key={page.path}
            to={page.path}
            end
            className={({ isActive }) =>
              `rounded-box px-3 py-1.5 text-sm font-medium no-underline ${isActive ? "bg-hover text-ink" : "text-muted hover:bg-hover"}`
            }
          >
            {page.label}
          </NavLink>
        ))}
      </nav>
      <PracticeBar />
    </>
  );
}
