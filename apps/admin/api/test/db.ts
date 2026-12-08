// A fresh database per test on the server at KURZHAAR_TEST_POSTGRES_URL (a superuser URL).
// Tests are skipped when it is not set.
import pg from 'pg';

export const SERVER_URL = process.env.KURZHAAR_TEST_POSTGRES_URL;
export const skip = SERVER_URL ? false : 'KURZHAAR_TEST_POSTGRES_URL is not set';

let counter = 0;

export function urlFor(user: string, password: string, database: string): string {
  const u = new URL(SERVER_URL!);
  u.username = user;
  u.password = password;
  u.pathname = `/${database}`;
  return u.toString();
}

export async function connect(url: string): Promise<pg.Client> {
  const c = new pg.Client({ connectionString: url });
  await c.connect();
  return c;
}

export interface TestDb {
  name: string;
  /** Superuser on the test database. */
  admin: pg.Client;
  /** URL of the migration role, which owns the database and may create roles but is no superuser. */
  migrateUrl: string;
  /** A new login role that is a member of `group` only, connected. */
  login(group: string): Promise<pg.Client>;
  /** The URL of a new login role that is a member of `group` only. */
  loginUrl(group: string): Promise<string>;
  drop(): Promise<void>;
}

export async function createDb(): Promise<TestDb> {
  const n = `${process.pid}_${Date.now() % 1_000_000}_${counter++}`;
  const name = `kz_admin_test_${n}`;
  const owner = `kz_migrator_${n}`;
  const server = await connect(SERVER_URL!);
  await server.query(`CREATE ROLE ${owner} LOGIN CREATEROLE PASSWORD 'pw'`);
  await server.query(`CREATE DATABASE ${name} OWNER ${owner}`);
  const admin = await connect(urlFor(new URL(SERVER_URL!).username, decodeURIComponent(new URL(SERVER_URL!).password), name));
  const logins: string[] = [];
  const clients: pg.Client[] = [];
  const db: TestDb = {
    name,
    admin,
    migrateUrl: urlFor(owner, 'pw', name),
    async loginUrl(group) {
      const role = `kz_login_${n}_${logins.length}`;
      logins.push(role);
      await server.query(`CREATE ROLE ${role} LOGIN PASSWORD 'pw' IN ROLE ${group}`);
      return urlFor(role, 'pw', name);
    },
    async login(group) {
      const c = await connect(await db.loginUrl(group));
      clients.push(c);
      return c;
    },
    async drop() {
      await Promise.all([...clients, admin].map((c) => c.end()));
      await server.query(`DROP DATABASE ${name} WITH (FORCE)`);
      // A pool of a test may still hold a connection; FORCE ended it, so the role can go.
      for (const r of [...logins, owner]) await server.query(`DROP ROLE ${r}`);
      await server.end();
    },
  };
  return db;
}
