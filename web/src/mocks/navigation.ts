import type { ShellNav } from "../api/client";

export const studentNav: ShellNav = {
  person: { display_name: "Aarav Sharma", roles: ["Student"] },
  sections: [
    { title: null, entries: [{ plugin: "home", path: "/", label: "Home" }] },
    {
      title: "Learn",
      entries: [
        { plugin: "labs", path: "/labs", label: "Labs" },
        { plugin: "grading", path: "/submissions", label: "Submissions" },
      ],
    },
    {
      title: "Compute",
      entries: [{ plugin: "finetune", path: "/finetune", label: "Fine-tune" }],
    },
  ],
};

export const adminNav: ShellNav = {
  person: { display_name: "Lakshmi Anand", roles: ["Admin"] },
  sections: [
    { title: null, entries: [{ plugin: "home", path: "/", label: "Home" }] },
    {
      title: "Compute",
      entries: [
        {
          plugin: "booking",
          path: "/admin/allocation",
          label: "GPU allocation",
        },
        {
          plugin: "monitoring",
          path: "/admin/monitoring",
          label: "Monitoring",
        },
      ],
    },
    {
      title: "People",
      entries: [
        { plugin: "people", path: "/admin/approvals", label: "Approvals" },
      ],
    },
  ],
};
const r0Home = {
  title: null,
  entries: [{ plugin: "home", path: "/", label: "Home" }],
};
const r0Ai = {
  title: "AI",
  entries: [
    { plugin: "chat", path: "/chat", label: "Chat" },
    { plugin: "chat", path: "/models", label: "Models" },
  ],
};
const r0About = {
  title: "About",
  entries: [{ plugin: "releases", path: "/releases", label: "What's built" }],
};

export const r0StudentNav: ShellNav = {
  person: { display_name: "Aarav Sharma", roles: ["Student"] },
  sections: [r0Home, r0Ai, r0About],
};

export const r0FacultyNav: ShellNav = {
  person: { display_name: "Priya Nair", roles: ["Faculty"] },
  sections: [r0Home, r0Ai, r0About],
};

export const r0AdminNav: ShellNav = {
  person: { display_name: "Lakshmi Anand", roles: ["Admin"] },
  sections: [
    r0Home,
    r0Ai,
    {
      title: "Administration",
      entries: [
        {
          plugin: "monitoring",
          path: "/admin/monitoring",
          label: "GPU monitoring",
        },
        { plugin: "people", path: "/admin/users", label: "People" },
      ],
    },
    r0About,
  ],
};

export const liveAdminNav: ShellNav = {
  person: { display_name: "Lakshmi Anand", roles: ["Admin"] },
  sections: [
    r0Home,
    {
      title: "AI",
      entries: [
        { plugin: "chat", path: "/chat", label: "Chat" },
        { plugin: "chat", path: "/models", label: "Models" },
      ],
    },
    {
      title: "Teaching",
      entries: [{ plugin: "grading", path: "/grading/review", label: "Grading" }],
    },
    {
      title: "Account",
      entries: [{ plugin: "notifications", path: "/settings/notifications", label: "Notifications" }],
    },
    {
      title: "Administration",
      entries: [
        { plugin: "admin", path: "/admin/settings", label: "Settings" },
        { plugin: "admin", path: "/admin/models", label: "Model catalogue" },
        { plugin: "admin", path: "/admin/audit", label: "Audit log" },
        { plugin: "gateway", path: "/admin/gateway", label: "Model gateway" },
        { plugin: "monitoring", path: "/admin/monitoring", label: "GPU monitoring" },
        { plugin: "notifications", path: "/admin/notifications/templates", label: "Notification templates" },
        { plugin: "notifications", path: "/admin/notifications/deliveries", label: "Notification log" },
        { plugin: "people", path: "/admin/users", label: "People" },
        { plugin: "people", path: "/admin/batches", label: "Batches" },
        { plugin: "people", path: "/admin/requests", label: "Requests" },
        { plugin: "clusterops", path: "/clusterops", label: "Cluster console" },
        { plugin: "booking", path: "/admin/allocation", label: "GPU allocation" },
        { plugin: "queue", path: "/admin/training-queue", label: "Waiting training jobs" },
        { plugin: "settings", path: "/admin/settings/sign-in", label: "Sign-in" },
        { plugin: "settings", path: "/admin/settings/connections", label: "Connections" },
        { plugin: "settings", path: "/admin/settings/features", label: "Features" },
      ],
    },
    {
      title: "Advanced",
      entries: [{ plugin: "access", path: "/admin/access", label: "Role permissions" }],
    },
    r0About,
  ],
};

export const facultyNav: ShellNav = {
  person: { display_name: "Priya Nair", roles: ["Faculty"] },
  sections: [
    r0Home,
    {
      title: "Teaching",
      entries: [
        { plugin: "labs", path: "/teaching/labs", label: "Labs" },
        { plugin: "labs", path: "/teaching/library", label: "Lab library" },
        { plugin: "grading", path: "/grading/review", label: "Grading" },
        { plugin: "people", path: "/batches", label: "My batches" },
      ],
    },
    r0About,
  ],
};

export const learnerNav: ShellNav = {
  person: { display_name: "Aarav Sharma", roles: ["Student"] },
  sections: [
    r0Home,
    {
      title: "Learn",
      entries: [
        { plugin: "labs", path: "/labs", label: "My labs" },
        { plugin: "grading", path: "/grading", label: "Grades" },
      ],
    },
    {
      title: "Compute",
      entries: [{ plugin: "people", path: "/gpu-hours", label: "Request GPU hours" }],
    },
    r0About,
  ],
};

export const researcherNav: ShellNav = {
  person: { display_name: "Diya Patel", roles: ["Researcher"] },
  sections: [
    r0Home,
    {
      title: "Compute",
      entries: [
        { plugin: "booking", path: "/research", label: "Research home" },
        { plugin: "queue", path: "/experiments", label: "My experiments" },
        { plugin: "finetune", path: "/finetune", label: "Fine-tune" },
      ],
    },
  ],
};
