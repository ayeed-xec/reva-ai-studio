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
