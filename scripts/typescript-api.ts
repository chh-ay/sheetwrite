import { API } from "typescript/async";

/** Longest one TypeScript API session may take; the slowest takes seconds. */
const SESSION_TIMEOUT_MS = 5 * 60_000;

/**
 * Runs `work` against a TypeScript API process started in `cwd`, and closes the process
 * afterwards. The API has no request timeout of its own, so a session that outlives the
 * limit fails with `step` in the message instead of leaving the script waiting on a pipe.
 */
export async function withTypeScriptApi<T>(
  step: string,
  cwd: string,
  work: (api: API) => Promise<T>,
): Promise<T> {
  const api = new API({ cwd });
  const session = (async () => {
    try {
      return await work(api);
    } finally {
      await api.close();
    }
  })();

  const expired = Promise.withResolvers<never>();
  const timer = setTimeout(() => {
    expired.reject(
      new Error(
        `${step}: the TypeScript API session did not finish in ${SESSION_TIMEOUT_MS / 60_000} minutes`,
      ),
    );
  }, SESSION_TIMEOUT_MS);

  try {
    return await Promise.race([session, expired.promise]);
  } finally {
    clearTimeout(timer);
  }
}
