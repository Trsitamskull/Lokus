import "./app.css";
import App from "./App.svelte";
import { mount } from "svelte";

async function iniciarAplicacion() {
  let demoApi = null;
  if (import.meta.env.DEV && typeof window !== "undefined") {
    const params = new URLSearchParams(window.location.search);
    if (params.get("demo") === "1") {
      const { iniciarModoDemo } = await import("./lib/demo/demoRuntime.js");
      demoApi = iniciarModoDemo(params);
    }
  }

  const app = mount(App, {
    target: document.getElementById("app"),
  });

  if (demoApi) {
    await demoApi.despuesDeMontar();
  }

  return app;
}

export default iniciarAplicacion();
