// The Platform Admin's session: the password stays in sessionStorage for the tab (PRD FR-6,
// docs/admin-access.md). Every call goes through `api`, which notices an expired or wrong
// password (401) and sends the admin back to the login page with a message saying what to do.
const KEY = "pasago-admin-password";

export type Api = (method: string, path: string, body?: unknown) => Promise<Response>;

class Session {
  password = $state(sessionStorage.getItem(KEY) ?? "");
  loggedIn = $state(false);
  /** Shown on the login page. */
  notice = $state("");
  /** Whether a stored password is being checked right now. */
  checking = $state(sessionStorage.getItem(KEY) !== null);

  api: Api = async (method, path, body) => {
    const res = await fetch(`/api/admin${path}`, {
      method,
      headers: {
        Authorization: `Bearer ${this.password}`,
        ...(body ? { "Content-Type": "application/json" } : {}),
      },
      body: body ? JSON.stringify(body) : undefined,
    });
    if (res.status === 401 && this.loggedIn) this.expire();
    return res;
  };

  /** Checks the password; true if it was accepted. */
  async login(password: string): Promise<boolean> {
    this.password = password;
    const res = await fetch("/api/admin/municipalities", { headers: { Authorization: `Bearer ${password}` } });
    this.checking = false;
    if (res.status === 401) {
      this.loggedIn = false;
      sessionStorage.removeItem(KEY);
      this.notice = "Falsches Passwort";
      return false;
    }
    if (!res.ok) {
      this.notice = "Der Server antwortet gerade nicht. Versuche es in einem Moment noch einmal.";
      return false;
    }
    sessionStorage.setItem(KEY, password);
    this.notice = "";
    this.loggedIn = true;
    return true;
  }

  expire() {
    this.loggedIn = false;
    sessionStorage.removeItem(KEY);
    this.notice = "Deine Sitzung ist abgelaufen. Melde dich bitte neu an.";
  }

  logout() {
    this.loggedIn = false;
    this.password = "";
    sessionStorage.removeItem(KEY);
    this.notice = "";
  }
}

export const session = new Session();
