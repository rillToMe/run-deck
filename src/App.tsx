import { useState } from "react";
import reactLogo from "./assets/react.svg";
import { greet as greetFromRust } from "./services/tauri";
import "./App.css";

function App() {
  const [greetMsg, setGreetMsg] = useState("");
  const [name, setName] = useState("");

  async function greet() {
    // Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
    setGreetMsg(await greetFromRust(name));
  }

  return (
    <main className="mx-auto flex min-h-screen max-w-3xl flex-col items-center justify-center gap-8 px-6 py-12 text-center">
      <h1 className="text-3xl font-semibold tracking-tight text-neutral-900">
        Welcome to Tauri + React
      </h1>

      <div className="flex items-center gap-8">
        <a href="https://vite.dev" target="_blank" className="inline-flex">
          <img src="/vite.svg" className="h-20 w-20" alt="Vite logo" />
        </a>
        <a href="https://tauri.app" target="_blank" className="inline-flex">
          <img src="/tauri.svg" className="h-20 w-20" alt="Tauri logo" />
        </a>
        <a href="https://react.dev" target="_blank" className="inline-flex">
          <img src={reactLogo} className="h-20 w-20" alt="React logo" />
        </a>
      </div>
      <p className="text-sm text-neutral-600">Click on the Tauri, Vite, and React logos to learn more.</p>

      <form
        className="flex w-full max-w-md gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          greet();
        }}
      >
        <input
          id="greet-input"
          className="min-w-0 flex-1 rounded-md border border-neutral-300 bg-white px-3 py-2 text-sm text-neutral-950 outline-none focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-neutral-500"
          onChange={(e) => setName(e.currentTarget.value)}
          placeholder="Enter a name..."
        />
        <button
          type="submit"
          className="rounded-md bg-neutral-900 px-4 py-2 text-sm font-medium text-white hover:bg-neutral-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-neutral-500"
        >
          Greet
        </button>
      </form>
      <p className="text-sm text-neutral-700">{greetMsg}</p>
    </main>
  );
}

export default App;
