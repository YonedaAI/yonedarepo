// The real account authorities run in workerd. Only Cloudflare's external Siteverify
// endpoint is simulated; these checks are not evidence of a real browser challenge.
import { beforeEach, afterEach, expect, it, vi } from 'vitest';
import { accountRoute } from '../../cloudflare/worker/accounts';
import { frontFetch } from '../../cloudflare/worker/front-routes';
import { signInWith } from '../../cloudflare/worker/oauth-identity';
import { platformFetch } from '../../cloudflare/worker/platform-routes';
import type { Env } from '../../cloudflare/worker/types';
import { workspace } from '../../cloudflare/worker/workspace';
import { scoped, usePlatformFixture } from './repo-fixture';

usePlatformFixture();
const origin = 'https://yoneda';
const config: Env = { ...scoped, SIGNUP_PROTECTION: 'on', TURNSTILE_SECRET: 'test-secret',
  TURNSTILE_SITE_KEY: 'test-sitekey', TURNSTILE_HOSTNAMES: 'yoneda',
  GITHUB_OAUTH_CLIENT_ID: 'client', GITHUB_OAUTH_CLIENT_SECRET: 'secret',
};
let result: unknown;
let verificationCalls = 0;
beforeEach(() => {
  result = { success: true, action: 'signup', hostname: 'yoneda' };
  verificationCalls = 0;
  const fetch = globalThis.fetch;
  vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
    if (String(input) === 'https://challenges.cloudflare.com/turnstile/v0/siteverify') {
      verificationCalls++;
      expect(new URLSearchParams(String(init?.body)).get('secret')).toBe('test-secret');
      return Response.json(result);
    }
    return fetch(input, init);
  });
});
afterEach(() => vi.restoreAllMocks());
function post(path: string, body: unknown, ip = '192.0.2.1', cookie?: string) {
  return new Request(origin + path, { method: 'POST', headers: {
    origin, 'content-type': 'application/json', 'cf-connecting-ip': ip,
    ...(cookie ? { cookie } : {}),
  }, body: JSON.stringify(body) });
}
const signup = (token?: string, email = 'new@yonedarepo.com', ip?: string) =>
  accountRoute(post('/api/auth/signup', { email, password: 'a long signup password',
    ...(token ? { turnstile_token: token } : {}) }, ip), config).then(r => r!);

it('refuses direct signup without a challenge, malformed proofs, wrong actions and other hosts', async () => {
  expect((await signup()).status).toBe(403);
  expect(verificationCalls).toBe(0);
  for (const [i, proof] of [{ success: false }, { success: true, action: 'login', hostname: 'yoneda' },
    { success: true, action: 'signup', hostname: 'dev.yonedarepo.com' }].entries()) {
    result = proof;
    expect((await signup('invalid-proof-' + i, 'new@yonedarepo.com', '192.0.2.' + (i + 2))).status).toBe(403);
  }
  expect((await workspace(config, 'new', { op: 'account_exists' })).exists).toBe(false);
});

it('fences concurrent cross-IP proof reuse even when Siteverify accepts both redemptions', async () => {
  const attempts = await Promise.all([
    signup('same-proof', 'first@yonedarepo.com', '192.0.2.10'),
    signup('same-proof', 'second@yonedarepo.com', '192.0.2.11'),
  ]);
  expect(attempts.map(r => r.status).sort()).toEqual([200, 403]);
});

it('fails closed when verification or its configuration is unavailable', async () => {
  const request = post('/api/auth/signup', {
    email: 'unavailable@yonedarepo.com', password: 'a long signup password',
    turnstile_token: 'fresh-proof',
  });
  const missing = await accountRoute(request, { ...config, TURNSTILE_SECRET: undefined });
  expect(missing?.status).toBe(503);
  expect(verificationCalls).toBe(0);
  result = null;
  expect((await signup('fresh-proof')).status).toBe(503);
  vi.mocked(globalThis.fetch).mockRejectedValueOnce(new TypeError('Network unavailable'));
  expect((await signup('another-proof', 'another@yonedarepo.com', '192.0.2.20')).status).toBe(503);
  expect((await workspace(config, 'new', { op: 'account_exists' })).exists).toBe(false);
});

it('limits account creation separately and leaves password login available', async () => {
  for (let i = 0; i < 3; i++)
    expect((await signup('proof-' + i, `owner${i}@yonedarepo.com`)).status).toBe(200);
  expect((await signup('proof-last', 'last@yonedarepo.com')).status).toBe(429);
  const login = await accountRoute(post('/api/auth/login', {
    username: 'owner0', password: 'a long signup password',
  }), config);
  expect(login?.status).toBe(200);
});

it('keeps the email allowance available when other clients fail their challenge', async () => {
  result = { success: false };
  for (let i = 0; i < 3; i++)
    expect((await signup('invalid-' + i, 'recipient@yonedarepo.com', '192.0.2.' + (30 + i))).status).toBe(403);
  result = { success: true, action: 'signup', hostname: 'yoneda' };
  expect((await signup('verified-proof', 'recipient@yonedarepo.com', '192.0.2.40')).status).toBe(200);
});

it('allows sessions and email confirmation but blocks repository and token creation until confirmed', async () => {
  const made = await signup('fresh-proof');
  expect(made.status).toBe(200);
  const cookie = made.headers.get('set-cookie')!.split(';')[0];
  const { username } = await made.json<{ username: string }>();
  for (const [path, body] of [
    ['/api/v1/repos', { name: 'confirmed-only' }],
    ['/api/v1/tokens', { name: 'cli', scopes: ['repo:read'] }],
  ] as const) {
    const denied = await platformFetch(post(path, body, '192.0.2.1', cookie), config);
    expect(denied.status).toBe(403);
    expect((await denied.json<any>()).error.code).toBe('EMAIL_UNVERIFIED');
  }
  // Native email confirmation is exercised without sending real email from a local test.
  await workspace(config, username, { op: 'email_token', token_hash: 'a'.repeat(64), purpose: 'welcome' });
  await workspace(config, username, { op: 'email_verify', token_hash: 'a'.repeat(64) });
  const issued = await platformFetch(post('/api/v1/tokens', { name: 'cli', scopes: ['repo:read'] }, '192.0.2.1', cookie), config);
  expect(issued.status).toBe(200);
});

it('requires a challenge for new provider accounts while existing provider sign-in stays available', async () => {
  const identity = { provider: 'github' as const, subject: '12345', login: 'provider_owner',
    email: 'provider@yonedarepo.com', name: null, avatar: null };
  expect(await signInWith(config, identity, 'a'.repeat(64))).toEqual({ kind: 'error', code: 'signup_required' });
  expect(await signInWith(config, identity, 'a'.repeat(64), {}, null, true)).toMatchObject({ kind: 'signed_in', created: true });
  expect(await signInWith(config, identity, 'b'.repeat(64))).toMatchObject({ kind: 'signed_in' });
  const missing = await frontFetch(post('/auth/github/start', {}), config);
  expect(missing.status).toBe(403);
  const start = await frontFetch(post('/auth/github/start', { turnstile_token: 'oauth-proof' }), config);
  expect(start.status).toBe(200);
  const url = new URL((await start.json<any>()).authorize_url);
  expect(url.origin).toBe('https://github.com');
  expect(start.headers.get('set-cookie')).toContain('yoneda_oauth=');
});
