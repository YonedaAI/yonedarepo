import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from '../../lib/api';
import { isProvider, type Provider } from './oauthModel';

export type SignupOptions = { required: boolean; sitekey: string | null };
export function useAuthOptions() {
  const [options, setOptions] = useState<{ providers: Provider[]; signup: SignupOptions } | null>(
    null,
  );
  const [failed, setFailed] = useState(false);
  const current = useRef(0);
  const reload = useCallback(() => {
    setFailed(false);
    const generation = ++current.current;
    api<{ providers: unknown[]; signup?: SignupOptions }>('auth/providers')
      .then(
        (r) =>
          current.current === generation &&
          setOptions({
            providers: r.providers.filter(isProvider),
            signup: r.signup ?? { required: false, sitekey: null },
          }),
      )
      .catch(() => current.current === generation && setFailed(true));
  }, []);
  useEffect(() => {
    reload();
    return () => {
      current.current++;
    };
  }, [reload]);
  return { options, failed, reload };
}
