// Browser challenge verification is an SDK adapter. Native authorities own allowances,
// single-use proof consumption, and account activation. No raw IP, token or email is stored.
import { bounded, durableJson } from './durable';
import { hmacHex } from './hmac';
import type { Env, Json } from './types';

export interface SignupProtectionBindings {
  SIGNUP_PROTECTION?: string;
  TURNSTILE_SITE_KEY?: string;
  TURNSTILE_SECRET?: string;
  TURNSTILE_HOSTNAMES?: string;
}

export const signupProtected = (env: Env) => env.SIGNUP_PROTECTION === 'on';
export const signupOptions = (env: Env) => ({
  required: signupProtected(env),
  sitekey: signupProtected(env) ? (env.TURNSTILE_SITE_KEY ?? null) : null,
});

function refused(code: string, message: string, status: number): never {
  throw Object.assign(new Error(message), { code, status });
}

async function authority(env: Env, key: string, command: Json) {
  if (!env.OWNER_TOKEN || !env.WORKSPACES)
    return refused(
      'SIGNUP_UNAVAILABLE',
      'Account creation is unavailable. Try again shortly.',
      503,
    );
  const digest = await hmacHex(env.OWNER_TOKEN, `yoneda:signup:v1\n${key}`);
  const id = env.WORKSPACES.idFromName(`signup:${digest}`);
  const result = await bounded(
    5000,
    durableJson<Json>(
      () => env.WORKSPACES.get(id),
      'https://workspace/command',
      JSON.stringify(command),
    ),
  );
  if (result.error)
    return refused(
      'SIGNUP_UNAVAILABLE',
      'Account creation is unavailable. Try again shortly.',
      503,
    );
  return result;
}

async function allowance(env: Env, mode: 'ip' | 'email', key: string) {
  const result = await authority(env, `${mode}:${key}`, {
    op: 'signup_rate_limit',
    mode,
    request: crypto.randomUUID().replaceAll('-', ''),
  });
  if (result.success !== true)
    refused('RATE_LIMITED', 'Too many account requests. Try again later.', 429);
}

/** Redeems before creating an account or recording a signup-enabled OAuth attempt. */
export async function verifySignup(req: Request, env: Env, token: unknown, email?: string) {
  if (!signupProtected(env)) return;
  if (!env.TURNSTILE_SECRET || !env.TURNSTILE_HOSTNAMES)
    refused('SIGNUP_UNAVAILABLE', 'Account creation is unavailable. Try again shortly.', 503);
  if (typeof token !== 'string' || !token || token.length > 2048)
    refused('SIGNUP_CHECK_REQUIRED', 'Complete the security check, then try again.', 403);
  await allowance(env, 'ip', req.headers.get('cf-connecting-ip') ?? 'unknown');
  const hostnames = new Set(
    env.TURNSTILE_HOSTNAMES.split(',')
      .map((h) => h.trim())
      .filter(Boolean),
  );
  let proof: { success?: boolean; action?: string; hostname?: string };
  const ip = req.headers.get('cf-connecting-ip');
  try {
    const r = await fetch('https://challenges.cloudflare.com/turnstile/v0/siteverify', {
      method: 'POST',
      headers: { 'content-type': 'application/x-www-form-urlencoded' },
      body: new URLSearchParams({
        secret: env.TURNSTILE_SECRET,
        response: token,
        ...(ip ? { remoteip: ip } : {}),
      }),
      signal: AbortSignal.timeout(10000),
    });
    if (!r.ok) throw new Error('Verification unavailable');
    const value = await r.json();
    if (!value || typeof value !== 'object') throw new Error('Invalid verification response');
    proof = value;
  } catch {
    return refused(
      'SIGNUP_UNAVAILABLE',
      'The security check is unavailable. Try again shortly.',
      503,
    );
  }
  if (proof.success !== true || proof.action !== 'signup' || !hostnames.has(proof.hostname ?? ''))
    refused('SIGNUP_CHECK_REQUIRED', 'Complete a new security check, then try again.', 403);
  // Siteverify replay detection converges asynchronously. This native transaction also
  // fences concurrent reuse across regions, email signup and provider signup.
  const spent = await authority(env, `proof:${token}`, {
    op: 'signup_proof_spend',
    request: crypto.randomUUID().replaceAll('-', ''),
  });
  if (spent.allowed !== true)
    refused('SIGNUP_CHECK_REQUIRED', 'Complete a new security check, then try again.', 403);
  // An unverified caller must not consume another address's signup allowance.
  if (email) await allowance(env, 'email', email);
}
