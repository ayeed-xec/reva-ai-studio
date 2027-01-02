import { useState } from "react";
import {
  checkConnection,
  checkLangfuse,
  type ConnectionCheck,
  type ConnectionName,
} from "./api";

export type CheckedName = ConnectionName | "langfuse";

export interface CheckState {
  busy: boolean;
  result?: ConnectionCheck;
  error?: string;
}

const untested: CheckState = { busy: false };

function ask(name: CheckedName) {
  return name === "langfuse" ? checkLangfuse() : checkConnection(name);
}

export function useConnectionChecks() {
  const [states, setStates] = useState<Partial<Record<CheckedName, CheckState>>>({});

  function put(name: CheckedName, state: CheckState) {
    setStates((now) => ({ ...now, [name]: state }));
  }

  async function check(name: CheckedName) {
    put(name, { busy: true });
    try {
      put(name, { busy: false, result: await ask(name) });
    } catch (error) {
      put(name, { busy: false, error: error instanceof Error ? error.message : "The check could not be run." });
    }
  }

  return {
    of: (name: CheckedName) => states[name] ?? untested,
    busy: Object.values(states).some((state) => state.busy),
    check,
    forget: (name: CheckedName) => {
      put(name, untested);
    },
  };
}

export function problemOf(state: CheckState): string | null {
  if (state.error !== undefined) {
    return state.error;
  }
  return state.result?.connected === false ? state.result.message : null;
}
