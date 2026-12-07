try {
  const saved = localStorage.getItem("color-scheme") || "dark";
  const theme = saved === "light" ? "light" : "dark";
  const meta = document.querySelector('meta[name="color-scheme"]');
  if (meta) meta.content = theme;
  document.documentElement.setAttribute("data-theme", theme);
} catch (_) {}
