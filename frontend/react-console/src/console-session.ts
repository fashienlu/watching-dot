export type EntryState = 'open' | 'disabled' | 'unauthorized'

// One lifetime per page. Only loading a new document can obtain a new session.
export function createConsoleSession(request: typeof fetch, onClose: () => void) {
  let state: EntryState = 'open'
  const lifetime = new AbortController()
  const listeners = new Set<() => void>()
  function close(next: Exclude<EntryState, 'open'>) {
    if (state !== 'open') return
    state = next
    lifetime.abort()
    onClose()
    listeners.forEach(notify => notify())
  }
  const send: typeof fetch = async (input, options) => {
    lifetime.signal.throwIfAborted()
    const caller = options?.signal ?? (input instanceof Request ? input.signal : null)
    const signal = caller ? AbortSignal.any([lifetime.signal, caller]) : lifetime.signal
    const response = await request(input, {...options, signal})
    const url = input instanceof Request ? input.url : String(input)
    if (response.status === 403 && response.headers.get('X-WD-Console') === 'disabled') {
      close('disabled')
    } else if (url === '/api/status' && (response.status === 401 || response.status === 403)) {
      // A feature-specific 403 does not invalidate unrelated tools.
      close('unauthorized')
    }
    lifetime.signal.throwIfAborted()
    return response
  }
  return {
    send,
    snapshot: (): EntryState => state,
    subscribe(notify: () => void) {
      listeners.add(notify)
      return () => { listeners.delete(notify) }
    },
  }
}

export const consoleSession = createConsoleSession((input, init) => fetch(input, init), () => {
  document.querySelector('meta[name="console-form"]')?.remove()
})
export const consoleFetch = consoleSession.send
