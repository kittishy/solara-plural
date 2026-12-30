import {
  currentAccount,
  selectAccount,
  forgetCopy,
  readRecord,
  readQueue,
  unlock,
  decode,
  commit,
} from '/offline-store.js';

const $ = (id) => document.getElementById(id);
const notice = (text) => {
  $('notice').textContent = text;
};
const tabs = ['context', 'people', 'notes', 'front'];
let account,
  vault,
  copy,
  queue,
  versions,
  tab = 'context',
  editing,
  busy = false;
const empty = () => ({ people: [], context: [], notes: [], front: [], time: null });

async function session() {
  const response = await fetch('/api/auth/session', {
    cache: 'no-store',
    signal: AbortSignal.timeout(7000),
  });
  if (!response.ok) throw Error('network');
  return (await response.json())?.user?.id;
}

async function api(path, method = 'GET', payload) {
  if (currentAccount() !== account) throw Error('account');
  const response = await fetch('/api/' + path, {
    method,
    cache: 'no-store',
    signal: AbortSignal.timeout(15000),
    headers: { 'X-Solara-System': account, 'Content-Type': 'application/json' },
    body: payload && JSON.stringify(payload),
  });
  if ([401, 403].includes(response.status)) throw Error('account');
  if (response.status === 409) throw Error('conflict');
  const result = await response.json();
  if (!response.ok || result.success !== true) throw Error('request');
  return result.data;
}

// Decode before replacing the old thumbnail. Never send the local copy to the profile API.
async function thumbnail(url) {
  if (!/^(https:\/\/|data:image\/|blob:)/i.test(url)) throw Error('image');
  const image = new Image();
  image.referrerPolicy = 'no-referrer';
  if (/^https:/i.test(url)) image.crossOrigin = 'anonymous';
  image.src = url;
  let timer;
  try {
    await Promise.race([
      image.decode(),
      new Promise((_, reject) => {
        timer = setTimeout(() => reject(Error('timeout')), 9000);
      }),
    ]);
    const canvas = document.createElement('canvas');
    const scale = Math.min(1, 320 / Math.max(image.naturalWidth, image.naturalHeight));
    canvas.width = Math.max(1, Math.round(image.naturalWidth * scale));
    canvas.height = Math.max(1, Math.round(image.naturalHeight * scale));
    canvas.getContext('2d').drawImage(image, 0, 0, canvas.width, canvas.height);
    const data = canvas.toDataURL('image/webp', 0.88);
    if (!data.startsWith('data:image/')) throw Error('image');
    return data;
  } finally {
    clearTimeout(timer);
    image.removeAttribute('src');
  }
}

async function preparePeople(previous) {
  const old = new Map(previous.map((p) => [p.id, p]));
  const members = [];
  let total;
  do {
    const page = await api('members?limit=500&offset=' + members.length);
    total = page.total;
    if (!page.data.length && members.length < total) throw Error('incomplete');
    members.push(...page.data);
  } while (members.length < total);
  if (new Set(members.map((p) => p.id)).size !== total) throw Error('incomplete');
  const output = [];
  for (let i = 0; i < members.length; i += 3) {
    output.push(
      ...(await Promise.all(
        members.slice(i, i + 3).map(async (member) => {
          const { id, name, pronouns, role, avatarUrl } = member;
          const item = { id, name, pronouns, role };
          if (!avatarUrl) return item;
          const before = old.get(id);
          const hash = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(avatarUrl));
          item.source = Array.from(new Uint8Array(hash)).join('.');
          if (before?.source === item.source && before.photo && !before.pending) {
            return { ...item, photo: before.photo, manual: before.manual };
          }
          try {
            item.photo = await thumbnail(avatarUrl);
          } catch {
            item.photo = before?.photo;
            item.pending = true;
          }
          return item;
        }),
      )),
    );
  }
  return output;
}

async function save(next, jobs) {
  versions = await commit(account, vault, next, jobs, versions);
  copy = next;
  queue = jobs;
  render();
}

async function refresh() {
  if (!navigator.onLine) {
    notice('Sem conexão. Alterações salvas ficam neste aparelho.');
    return;
  }
  const liveAccount = await session();
  if (liveAccount && liveAccount !== account) {
    $('workspace').hidden = true;
    await forgetCopy();
    location.replace('/offline.html');
    return;
  }
  if (!liveAccount) throw Error('account');
  notice('Sincronizando…');
  let conflicts = 0;
  const acknowledged = new Set();
  for (const job of [...queue]) {
    try {
      if (job.method === 'PUT') await api('continuity', 'PUT', job.payload);
      else await api('continuity', 'PATCH', job.payload);
      acknowledged.add(job);
    } catch (e) {
      if (e.message !== 'conflict') throw e;
      conflicts++;
    }
  }
  const next = empty();
  const records = await api('continuity');
  next.context = records.items.filter((r) => r.kind === 'context' && !r.extra?.trashedAt);
  for (let offset = 0; ; offset += 200) {
    const notes = await api('notes?limit=200&offset=' + offset);
    next.notes.push(...notes);
    if (notes.length < 200) break;
  }
  const front = await api('front');
  const past = await api('front/history?limit=50&offset=0');
  next.front = front ? [front, ...past] : past;
  next.people = await preparePeople(copy.people);
  next.time = Date.now();
  await save(
    next,
    queue.filter((job) => !acknowledged.has(job)),
  );
  const ready = await shellReady();
  notice(
    !ready
      ? 'Cópia salva, mas o modo offline ainda não está instalado. Reconecte e sincronize novamente.'
      : conflicts
        ? 'Há versões diferentes. Escolha como preservar as alterações pendentes.'
        : next.people.some((m) => m.pending)
          ? 'Dados atualizados. Confira as fotos pendentes em Membros.'
          : 'Cópia atualizada.',
  );
}

async function run(action) {
  if (busy) return;
  busy = true;
  $('workspace').disabled = true;
  try {
    await action();
  } catch (e) {
    if (e.message === 'account') notice('Confira a conta e entre novamente para sincronizar.');
    else if (e.name === 'QuotaExceededError')
      notice('Espaço insuficiente. A última operação não foi salva.');
    else if (e.message === 'stale') notice('Outra aba alterou a cópia. Reabra antes de continuar.');
    else notice('Não foi possível concluir. Confira as pendências e tente novamente.');
  } finally {
    busy = false;
    $('workspace').disabled = false;
  }
}

function node(tag, value) {
  const el = document.createElement(tag);
  el.textContent = value ?? '';
  return el;
}

function action(card, label, fn) {
  const button = node('button', label);
  button.onclick = fn;
  card.append(button);
}

function edit(item) {
  editing = item;
  $('editorLabel').textContent = item ? 'Editar nota de continuidade' : 'Nota rápida';
  $('body').value = item?.body || '';
  $('body').maxLength = item ? 20000 : 4000;
  $('cancel').hidden = !item;
  if (item) $('body').focus();
}

function draft(body) {
  const now = new Date();
  const date = new Date(now.getTime() - now.getTimezoneOffset() * 60000).toISOString().slice(0, 10);
  return { method: 'PUT', payload: { systemId: account, id: crypto.randomUUID(), date, body } };
}

async function enqueue(job) {
  await save(copy, [...queue, job]);
  edit(null);
  notice('Salvo no aparelho.');
  await refresh();
}

function render() {
  const pending = copy.people.filter((m) => m.pending).length;
  const when = copy.time ? new Date(copy.time).toLocaleString('pt-BR') : 'ainda não preparada';
  const jobs = queue.length === 1 ? '1 alteração pendente' : queue.length + ' alterações pendentes';
  const photos = pending === 1 ? '1 foto pendente' : pending + ' fotos pendentes';
  $('stats').textContent = 'Última cópia · ' + when + ' · ' + jobs + ' · ' + photos;
  $('size').textContent = 'Dados protegidos · ' + Math.ceil(versions.bytes / 1024) + ' KB';
  $('editor').hidden = tab !== 'context';
  tabs.forEach((t) => $(t).setAttribute('aria-pressed', String(t === tab)));
  const list = $('list');
  list.replaceChildren();
  const search = $('search').value.trim().toLowerCase();
  if (tab === 'context')
    for (const job of queue) {
      const card = node('article');
      card.append(node('b', 'Pendente'), node('p', job.payload.body ?? 'Mover para a lixeira'));
      if (job.method === 'PATCH') {
        const remote = copy.context.find((r) => r.id === job.payload.id);
        if (!remote || remote.updatedAt !== job.payload.expectedUpdatedAt) {
          card.append(node('p', 'Servidor · ' + (remote?.body || 'Registro indisponível')));
          if (job.payload.body)
            action(card, 'Salvar como nova nota', () =>
              run(async () => {
                await save(
                  copy,
                  queue.map((j) => (j === job ? draft(job.payload.body) : j)),
                );
                await refresh();
              }),
            );
          action(card, 'Descartar alteração local', () =>
            run(async () => {
              if (confirm('Descartar esta alteração pendente?'))
                await save(
                  copy,
                  queue.filter((j) => j !== job),
                );
            }),
          );
        }
      }
      list.append(card);
    }
  const names = new Map(copy.people.map((m) => [m.id, m.name]));
  for (const item of copy[tab]) {
    let title = item.name || item.title;
    let body = item.body || item.content || [item.pronouns, item.role].filter(Boolean).join(' · ');
    if (tab === 'front') {
      title = item.memberIds.map((id) => names.get(id) || 'Membro').join(', ');
      body =
        new Date(item.startedAt).toLocaleString('pt-BR') +
        ' — ' +
        (item.endedAt ? new Date(item.endedAt).toLocaleString('pt-BR') : 'em front na última cópia');
    }
    if (
      !String(title + ' ' + body)
        .toLowerCase()
        .includes(search)
    )
      continue;
    const card = node('article');
    if (item.photo) {
      const image = node('img');
      image.alt = '';
      image.src = item.photo;
      card.append(image);
    }
    const text = node('div');
    text.append(node('b', title), node('p', body));
    card.append(text);
    if (item.manual) text.append(node('small', 'Foto só deste aparelho'));
    if (item.pending) {
      text.append(node('small', item.photo ? 'Foto anterior preservada' : 'Foto pendente'));
      action(card, 'Escolher foto só para este aparelho', () => {
        const input = document.createElement('input');
        input.type = 'file';
        input.accept = 'image/*';
        input.onchange = () =>
          run(async () => {
            if (!input.files.length) return;
            const url = URL.createObjectURL(input.files[0]);
            try {
              const photo = await thumbnail(url);
              const people = copy.people.map((m) =>
                m.id === item.id && m.source === item.source
                  ? { ...m, photo, pending: false, manual: true }
                  : m,
              );
              await save({ ...copy, people }, queue);
              notice('Foto salva somente no aparelho.');
            } finally {
              URL.revokeObjectURL(url);
            }
          });
        input.click();
      });
    }
    if (tab === 'context' && !queue.some((j) => j.payload.id === item.id)) {
      action(card, 'Editar', () => {
        if (!$('body').value || confirm('Substituir o texto em edição?')) edit(item);
      });
      action(card, 'Lixeira', () =>
        run(async () => {
          if ($('body').value) return notice('Salve o texto em edição antes de continuar.');
          if (!confirm('Mover esta nota para a lixeira na próxima sincronização?')) return;
          await enqueue({
            method: 'PATCH',
            payload: {
              id: item.id,
              expectedUpdatedAt: item.updatedAt,
              extra: { ...item.extra, trashedAt: new Date().toISOString() },
            },
          });
        }),
      );
    }
    list.append(card);
  }
  if (!list.childElementCount) list.append(node('p', 'Nenhum registro nesta seção.'));
}

async function shellReady() {
  try {
    const resources = ['/offline.html', '/offline-store.js', '/offline-app.js'];
    const cached = await Promise.all(resources.map((path) => caches.match(path)));
    return Boolean(navigator.serviceWorker.controller && cached.every((r) => r?.ok));
  } catch {
    return false;
  }
}

async function start() {
  if (!navigator.serviceWorker || !crypto.subtle || !window.indexedDB) {
    notice('Este navegador não oferece armazenamento offline protegido.');
    return;
  }
  if (navigator.onLine) {
    if (!(await shellReady())) {
      await navigator.serviceWorker.register('/service-worker.js', { scope: '/' }).catch(() => {});
    }
    try {
      const id = await session();
      if (!id) {
        notice('Entre no Solara para preparar ou acessar a cópia.');
        return;
      }
      await selectAccount(id);
    } catch {
      /* Captive network or server down. Require the local password. */
    }
  }
  account = currentAccount();
  if (!account) {
    notice('Abra Configurações e prepare a cópia enquanto tiver conexão.');
    return;
  }
  const existing = await readRecord(account);
  const pending = await readQueue(account);
  const setup = !existing && !pending;
  if (setup && !navigator.onLine) {
    notice('Conecte-se para preparar a primeira cópia.');
    return;
  }
  $('gate').hidden = false;
  $('confirmLabel').hidden = !setup;
  $('enter').textContent = setup ? 'Preparar neste aparelho' : 'Desbloquear';
  $('hint').textContent = setup
    ? 'Crie uma senha exclusiva de pelo menos 10 caracteres. A cópia criptografada inclui perfis, fotos, notas, contextos e os 50 últimos registros de front. A senha não pode ser recuperada. Use apenas em aparelho pessoal.'
    : 'Use a senha criada neste aparelho. A cópia é independente da senha da conta.';
  notice(setup ? 'Preparação inicial' : 'Cópia protegida');
  $('gate').onsubmit = async (event) => {
    event.preventDefault();
    const password = $('password').value;
    if (setup && password !== $('confirm').value) return notice('As senhas precisam ser iguais.');
    $('enter').disabled = true;
    try {
      vault = await unlock(password, (existing || pending)?.salt);
      copy = existing ? await decode(existing, vault.key, 'copy:' + account) : empty();
      queue = pending ? await decode(pending, vault.key, 'queue:' + account) : [];
      if (currentAccount() !== account) return location.reload();
      versions = {
        copy: existing?.version,
        queue: pending?.version,
        bytes: (existing?.data.byteLength || 0) + (pending?.data.byteLength || 0),
      };
    } catch {
      notice('Não foi possível desbloquear. Confira a senha local.');
      $('enter').disabled = false;
      return;
    }
    $('gate').reset();
    $('gate').hidden = true;
    $('workspace').hidden = false;
    render();
    if (setup) navigator.storage?.persist?.().catch(() => {});
    await run(refresh);
  };
}

$('editor').onsubmit = (event) => {
  event.preventDefault();
  const body = $('body').value.trim();
  if (!body) return;
  const job = editing
    ? { method: 'PATCH', payload: { id: editing.id, body, expectedUpdatedAt: editing.updatedAt } }
    : draft(body);
  void run(() => enqueue(job));
};
$('cancel').onclick = () => edit(null);
$('search').oninput = render;
for (const t of tabs)
  $(t).onclick = () => {
    tab = t;
    $('search').value = '';
    render();
  };
$('sync').onclick = () => run(refresh);
$('lock').onclick = () => location.reload();
$('remove').onclick = () =>
  run(async () => {
    if (queue.length || $('body').value) return notice('Salve e sincronize antes de remover a cópia.');
    if (confirm('Remover a cópia deste aparelho? Os dados no servidor serão mantidos.')) {
      await forgetCopy();
      location.replace('/');
    }
  });
$('clean').onclick = () =>
  run(async () => {
    for (const name of await caches.keys()) {
      if (!/^solara-v\d+-static$/.test(name)) continue;
      const cache = await caches.open(name);
      for (const req of await cache.keys()) {
        if (new URL(req.url).pathname.startsWith('/_next/static/')) await cache.delete(req);
      }
    }
    notice('Arquivos temporários removidos. A cópia e as pendências foram mantidas.');
  });
window.addEventListener('online', () => {
  if (versions) void run(refresh);
});
window.addEventListener('offline', () => {
  if (versions) notice('Sem conexão. Salve antes de fechar.');
});
window.addEventListener('storage', () => {
  if (account && currentAccount() !== account) {
    $('body').value = '';
    $('workspace').hidden = true;
    location.replace('/offline.html');
  }
});
window.addEventListener('pageshow', (event) => {
  if (event.persisted) location.reload();
});
window.addEventListener('beforeunload', (event) => {
  if ($('body').value) {
    event.preventDefault();
    event.returnValue = true;
  }
});
document.addEventListener('visibilitychange', () => {
  if (!document.hidden && versions && (queue.length || Date.now() - copy.time > 60000))
    void run(refresh);
});
start().catch(() =>
  notice('Armazenamento indisponível. Verifique o espaço e as permissões do navegador.'),
);
