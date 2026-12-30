// IndexedDB contains ciphertext only. The passphrase and unlocked key stay in memory.
const marker = 'solara:offline:account';
const storeName = 'copies';
const encode = (value) => new TextEncoder().encode(value);
const random = (n) => crypto.getRandomValues(new Uint8Array(n));

async function transaction(mode, operation) {
  const db = await new Promise((resolve, reject) => {
    const req = indexedDB.open('solara-offline-v1', 1);
    req.onupgradeneeded = () => req.result.createObjectStore(storeName);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
  try {
    return await new Promise((resolve, reject) => {
      const tx = db.transaction(storeName, mode);
      tx.onabort = () => reject(tx.error || Error('stale'));
      const result = operation(tx.objectStore(storeName), tx);
      tx.oncomplete = () => resolve(result?.result);
    });
  } finally {
    db.close();
  }
}

export function currentAccount() {
  return localStorage.getItem(marker);
}

export async function forgetCopy() {
  const id = currentAccount();
  localStorage.removeItem(marker);
  // Keep only encrypted unsent work for the same account on its next login.
  if (id) await transaction('readwrite', (store) => store.delete('copy:' + id));
}

export async function selectAccount(id) {
  if (currentAccount() === id) return;
  await forgetCopy();
  localStorage.setItem(marker, id);
}

export function readRecord(id) {
  return transaction('readonly', (store) => store.get('copy:' + id));
}

export function readQueue(id) {
  return transaction('readonly', (store) => store.get('queue:' + id));
}

export async function unlock(password, salt = random(16)) {
  const secret = await crypto.subtle.importKey('raw', encode(password), 'PBKDF2', false, ['deriveKey']);
  const key = await crypto.subtle.deriveKey(
    { name: 'PBKDF2', salt, iterations: 600000, hash: 'SHA-256' },
    secret,
    { name: 'AES-GCM', length: 256 },
    false,
    ['encrypt', 'decrypt'],
  );
  return { key, salt };
}

export async function decode(record, key, label) {
  const data = await crypto.subtle.decrypt(
    { name: 'AES-GCM', iv: record.iv, additionalData: encode(label) },
    key,
    record.data,
  );
  return JSON.parse(new TextDecoder().decode(data));
}

async function seal(value, vault, label) {
  const iv = random(12);
  const data = await crypto.subtle.encrypt(
    { name: 'AES-GCM', iv, additionalData: encode(label) },
    vault.key,
    encode(JSON.stringify(value)),
  );
  return { iv, salt: vault.salt, data, version: crypto.randomUUID() };
}

// Replace both records atomically. Another tab or logout invalidates this write.
export async function commit(id, vault, snapshot, jobs, versions) {
  const copy = await seal(snapshot, vault, 'copy:' + id);
  const queue = jobs.length ? await seal(jobs, vault, 'queue:' + id) : null;
  await transaction('readwrite', (store, tx) => {
    const a = store.get('copy:' + id);
    const b = store.get('queue:' + id);
    b.onsuccess = () => {
      if (
        currentAccount() !== id ||
        a.result?.version !== versions.copy ||
        b.result?.version !== versions.queue
      )
        return tx.abort();
      store.put(copy, 'copy:' + id);
      if (queue) store.put(queue, 'queue:' + id);
      else store.delete('queue:' + id);
    };
  });
  return {
    copy: copy.version,
    queue: queue?.version,
    bytes: copy.data.byteLength + (queue?.data.byteLength || 0),
  };
}
