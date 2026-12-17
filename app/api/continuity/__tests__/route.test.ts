import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  findRecords: vi.fn(),
  findMembers: vi.fn(),
  insert: vi.fn(),
  insertValues: vi.fn(),
  insertReturning: vi.fn(),
  update: vi.fn(),
  updateSet: vi.fn(),
  updateWhere: vi.fn(),
  updateReturning: vi.fn(),
  deleteFn: vi.fn(),
  deleteWhere: vi.fn(),
  deleteReturning: vi.fn(),
  requireSystemAuth: vi.fn(),
}));

vi.mock('@/lib/db', () => ({
  db: {
    query: {
      continuityRecords: {
        findMany: mocks.findRecords,
      },
      members: {
        findMany: mocks.findMembers,
      },
    },
    insert: mocks.insert,
    update: mocks.update,
    delete: mocks.deleteFn,
  },
}));

vi.mock('@/lib/api/helpers', () => ({
  requireSystemAuth: mocks.requireSystemAuth,
  ok: <T>(data: T, status = 200, init?: { headers?: Record<string, string> }) =>
    Response.json({ success: true, data }, { status, headers: init?.headers }),
  err: (message: string, status = 400) =>
    Response.json({ success: false, error: message }, { status }),
  parseJsonRecord: async (request: Request) => {
    try {
      const data = await request.json();
      if (typeof data !== 'object' || data === null || Array.isArray(data)) {
        return {
          error: Response.json(
            { success: false, error: 'JSON payload must be an object' },
            { status: 400 },
          ),
        };
      }
      return { data };
    } catch {
      return {
        error: Response.json(
          { success: false, error: 'Invalid JSON payload' },
          { status: 400 },
        ),
      };
    }
  },
}));

vi.mock('@paralleldrive/cuid2', () => ({
  createId: () => 'record_new',
}));

import { DELETE, GET, PATCH, POST, PUT } from '../route';

function row(overrides: Record<string, unknown> = {}) {
  return {
    id: 'record_1',
    systemId: 'system_a',
    memberId: 'member_1',
    kind: 'handoff',
    title: 'Troca de turno',
    body: 'Mensagem para o próximo turno',
    date: '2026-12-16',
    extra: '{"priority":"high"}',
    createdAt: new Date('2026-12-16T12:00:00.000Z'),
    updatedAt: new Date('2026-12-16T12:30:00.000Z'),
    ...overrides,
  };
}

function jsonRequest(url: string, method: string, body: unknown) {
  return new Request(url, { method, body: JSON.stringify(body) });
}

describe('/api/continuity', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.requireSystemAuth.mockResolvedValue({ systemId: 'system_a' });
    mocks.findRecords.mockResolvedValue([]);
    mocks.findMembers.mockResolvedValue([]);
    mocks.insert.mockReturnValue({ values: mocks.insertValues });
    mocks.insertValues.mockReturnValue({ returning: mocks.insertReturning });
    mocks.insertReturning.mockImplementation(async () => {
      const values = mocks.insertValues.mock.calls[0][0];
      const now = new Date('2026-12-16T12:00:00.000Z');
      return [{ ...values, createdAt: now, updatedAt: now }];
    });
    mocks.update.mockReturnValue({ set: mocks.updateSet });
    mocks.updateSet.mockReturnValue({ where: mocks.updateWhere });
    mocks.updateWhere.mockReturnValue({ returning: mocks.updateReturning });
    mocks.updateReturning.mockResolvedValue([]);
    mocks.deleteFn.mockReturnValue({ where: mocks.deleteWhere });
    mocks.deleteWhere.mockReturnValue({ returning: mocks.deleteReturning });
    mocks.deleteReturning.mockResolvedValue([]);
  });

  it('rejects a malformed optimistic version before an update', async () => {
    const response = await PATCH(jsonRequest('http://localhost/api/continuity', 'PATCH', { id:'vote', title:'Vote', expectedUpdatedAt:'x' }));
    expect(response.status).toBe(400);
    expect(mocks.update).not.toHaveBeenCalled();
  });

  it('returns a conflict when a versioned update cannot match', async () => {
    const response = await PATCH(jsonRequest('http://localhost/api/continuity', 'PATCH', { id:'vote', title:'Vote', expectedUpdatedAt:'2026-12-16T13:00:00.000Z' }));
    expect(response.status).toBe(409);
  });

  describe('GET', () => {
    it('retorna registros do sistema em ordem mais recente com extra tipado e sem vazar systemId', async () => {
      mocks.findRecords.mockResolvedValue([row()]);

      const response = await GET(new Request('https://solara.local/api/continuity'));
      const body = await response.json();
      const args = mocks.findRecords.mock.calls[0][0];

      expect(response.status).toBe(200);
      expect(body).toEqual({
        success: true,
        data: {
          items: [
            {
              id: 'record_1',
              kind: 'handoff',
              title: 'Troca de turno',
              body: 'Mensagem para o próximo turno',
              memberId: 'member_1',
              date: '2026-12-16',
              extra: { priority: 'high' },
              createdAt: '2026-12-16T12:00:00.000Z',
              updatedAt: '2026-12-16T12:30:00.000Z',
            },
          ],
        },
      });
      expect(args.where).toBeDefined();
      expect(typeof args.orderBy).toBe('function');

      const descCalls: unknown[] = [];
      args.orderBy(
        { createdAt: 'createdAt' },
        {
          desc: (col: unknown) => {
            descCalls.push(col);
            return col;
          },
        },
      );
      expect(descCalls).toEqual(['createdAt']);

      expect(response.headers.get('cache-control')).toContain('private');
      expect(response.headers.get('cache-control')).toContain('no-store');
      expect(response.headers.get('vary')).toContain('Cookie');
    });

    it('degrada extra inválido para objeto vazio e preserva acentos e nulos', async () => {
      mocks.findRecords.mockResolvedValue([
        row({
          memberId: null,
          date: null,
          body: 'Coração — ação',
          extra: 'não é json',
        }),
      ]);

      const response = await GET(new Request('https://solara.local/api/continuity'));
      const body = await response.json();

      expect(body.data.items[0]).toMatchObject({
        memberId: null,
        date: null,
        body: 'Coração — ação',
        extra: {},
      });
    });

    it('exige autenticação', async () => {
      mocks.requireSystemAuth.mockResolvedValue({
        error: Response.json({ success: false, error: 'Unauthorized' }, { status: 401 }),
      });

      const response = await GET(new Request('https://solara.local/api/continuity'));

      expect(response.status).toBe(401);
      expect(mocks.findRecords).not.toHaveBeenCalled();
    });
  });

  describe('PUT offline drafts', () => {
    const input = { id: 'e181489a-a95a-4b32-99a7-cba6a4b76552', systemId: 'system_a', body: 'Pausa', date: '2026-12-16' };
    it('rejects an account change before writing', async () => {
      const response = await PUT(jsonRequest('http://localhost/api/continuity', 'PUT', { ...input, systemId: 'system_b' }));
      expect(response.status).toBe(409);
      expect(mocks.insert).not.toHaveBeenCalled();
    });
    it('uses the same account-bound primary key and ignores duplicates', async () => {
      const ignore = vi.fn();
      mocks.insertValues.mockReturnValue({ onConflictDoNothing: ignore });
      for (let n = 0; n < 2; n++) {
        const result = await PUT(jsonRequest('http://localhost/api/continuity', 'PUT', input));
        expect(result.status).toBe(200);
      }
      const first = mocks.insertValues.mock.calls[0][0];
      expect(first).toMatchObject({ systemId: 'system_a', kind: 'context', body: input.body });
      expect(first.id).toBe(mocks.insertValues.mock.calls[1][0].id);
      expect(first.id).not.toContain(input.systemId);
      expect(ignore).toHaveBeenCalledTimes(2);
    });
  });

  describe('POST', () => {
    const validBody = {
      kind: 'letter',
      title: 'Carta com coração',
      body: 'Querida equipe — obrigada pela presença!',
      memberId: 'member_1',
      date: '2026-12-16T09:30:00-03:00',
      extra: { acento: 'café', tags: ['presença'] },
      systemId: 'system_b',
    };

    it('cria registro vinculado ao sistema autenticado', async () => {
      mocks.findMembers.mockResolvedValue([{ id: 'member_1' }]);

      const response = await POST(
        jsonRequest('https://solara.local/api/continuity', 'POST', validBody),
      );
      const body = await response.json();
      const inserted = mocks.insertValues.mock.calls[0][0];

      expect(response.status).toBe(201);
      expect(body.success).toBe(true);
      expect(body.data.item).toMatchObject({
        id: 'record_new',
        kind: 'letter',
        title: 'Carta com coração',
        body: 'Querida equipe — obrigada pela presença!',
        memberId: 'member_1',
        date: '2026-12-16T09:30:00-03:00',
        extra: { acento: 'café', tags: ['presença'] },
      });
      expect(body.data.item).not.toHaveProperty('systemId');
      expect(typeof body.data.item.createdAt).toBe('string');
      expect(typeof body.data.item.updatedAt).toBe('string');
      expect(inserted).toMatchObject({
        systemId: 'system_a',
        memberId: 'member_1',
        kind: 'letter',
        title: 'Carta com coração',
        body: 'Querida equipe — obrigada pela presença!',
        date: '2026-12-16T09:30:00-03:00',
        extra: JSON.stringify({ acento: 'café', tags: ['presença'] }),
      });
      expect(mocks.findMembers).toHaveBeenCalledOnce();
    });

    it('rejeita memberId de outro sistema sem inserir', async () => {
      mocks.findMembers.mockResolvedValue([]);

      const response = await POST(
        jsonRequest('https://solara.local/api/continuity', 'POST', validBody),
      );
      const body = await response.json();

      expect(response.status).toBe(400);
      expect(body.success).toBe(false);
      expect(body.error).toContain('does not belong');
      expect(mocks.insert).not.toHaveBeenCalled();
    });

    it('aceita criação sem memberId/date/extra', async () => {
      const response = await POST(
        jsonRequest('https://solara.local/api/continuity', 'POST', {
          kind: 'checkin',
          title: 'Check-in',
        }),
      );
      const body = await response.json();
      const inserted = mocks.insertValues.mock.calls[0][0];

      expect(response.status).toBe(201);
      expect(mocks.findMembers).not.toHaveBeenCalled();
      expect(inserted).toMatchObject({
        memberId: null,
        date: null,
        body: '',
        extra: '{}',
      });
      expect(body.data.item.extra).toEqual({});
    });

    it.each([
      [{ kind: 'unknown', title: 'Ok' }],
      [{ kind: 'context' }],
      [{ kind: 'context', title: '   ' }],
      [{ kind: 'context', title: 'a'.repeat(201) }],
      [{ kind: 'context', title: 'Ok', extra: ['não-plano'] }],
      [{ kind: 'context', title: 'Ok', date: '31/12/2026' }],
    ])('rejeita payload inválido %j', async (payload) => {
      const response = await POST(
        jsonRequest('https://solara.local/api/continuity', 'POST', payload),
      );

      expect(response.status).toBe(400);
      expect(mocks.insert).not.toHaveBeenCalled();
    });

    it('rejeita JSON malformado', async () => {
      const response = await POST(
        new Request('https://solara.local/api/continuity', {
          method: 'POST',
          body: '{inválido',
        }),
      );

      expect(response.status).toBe(400);
      expect(mocks.insert).not.toHaveBeenCalled();
    });

    it('exige autenticação', async () => {
      mocks.requireSystemAuth.mockResolvedValue({
        error: Response.json({ success: false, error: 'Unauthorized' }, { status: 401 }),
      });

      const response = await POST(
        jsonRequest('https://solara.local/api/continuity', 'POST', validBody),
      );

      expect(response.status).toBe(401);
      expect(mocks.insert).not.toHaveBeenCalled();
    });
  });

  describe('PATCH', () => {
    it('atualiza parcialmente e retorna o item atualizado', async () => {
      mocks.updateReturning.mockResolvedValue([
        row({
          title: 'Título novo com acentuação',
          date: null,
          extra: '{"done":true}',
          updatedAt: new Date('2026-12-16T13:00:00.000Z'),
        }),
      ]);

      const response = await PATCH(
        jsonRequest('https://solara.local/api/continuity', 'PATCH', {
          id: 'record_1',
          title: 'Título novo com acentuação',
          date: null,
          extra: { done: true },
          systemId: 'system_b',
        }),
      );
      const body = await response.json();
      const updates = mocks.updateSet.mock.calls[0][0];

      expect(response.status).toBe(200);
      expect(body.data.item).toMatchObject({
        id: 'record_1',
        title: 'Título novo com acentuação',
        date: null,
        extra: { done: true },
        updatedAt: '2026-12-16T13:00:00.000Z',
      });
      expect(updates).toEqual({
        updatedAt: expect.any(Date),
        title: 'Título novo com acentuação',
        date: null,
        extra: '{"done":true}',
      });
      expect(updates).not.toHaveProperty('id');
      expect(updates).not.toHaveProperty('systemId');
      expect(mocks.updateWhere).toHaveBeenCalledOnce();
    });

    it('permite limpar memberId sem consultar membros', async () => {
      mocks.updateReturning.mockResolvedValue([row({ memberId: null })]);

      const response = await PATCH(
        jsonRequest('https://solara.local/api/continuity', 'PATCH', {
          id: 'record_1',
          memberId: null,
        }),
      );

      expect(response.status).toBe(200);
      expect(mocks.findMembers).not.toHaveBeenCalled();
      expect(mocks.updateSet.mock.calls[0][0]).toMatchObject({ memberId: null });
    });

    it('rejeita memberId de outro sistema sem atualizar', async () => {
      mocks.findMembers.mockResolvedValue([]);

      const response = await PATCH(
        jsonRequest('https://solara.local/api/continuity', 'PATCH', {
          id: 'record_1',
          memberId: 'member_outro',
        }),
      );

      expect(response.status).toBe(400);
      expect(mocks.update).not.toHaveBeenCalled();
    });

    it('retorna 404 quando o registro não existe ou é de outro sistema', async () => {
      mocks.updateReturning.mockResolvedValue([]);

      const response = await PATCH(
        jsonRequest('https://solara.local/api/continuity', 'PATCH', {
          id: 'record_other_tenant',
          title: 'Tentativa',
        }),
      );

      expect(response.status).toBe(404);
      expect(mocks.updateWhere).toHaveBeenCalledOnce();
    });

    it('rejeita patch sem id ou sem campos', async () => {
      const missingId = await PATCH(
        jsonRequest('https://solara.local/api/continuity', 'PATCH', { title: 'Ok' }),
      );
      const noFields = await PATCH(
        jsonRequest('https://solara.local/api/continuity', 'PATCH', { id: 'record_1' }),
      );

      expect(missingId.status).toBe(400);
      expect(noFields.status).toBe(400);
      expect(mocks.update).not.toHaveBeenCalled();
    });

    it('exige autenticação', async () => {
      mocks.requireSystemAuth.mockResolvedValue({
        error: Response.json({ success: false, error: 'Unauthorized' }, { status: 401 }),
      });

      const response = await PATCH(
        jsonRequest('https://solara.local/api/continuity', 'PATCH', {
          id: 'record_1',
          title: 'Ok',
        }),
      );

      expect(response.status).toBe(401);
      expect(mocks.update).not.toHaveBeenCalled();
    });
  });

  describe('DELETE', () => {
    it('exclui o registro do sistema autenticado', async () => {
      mocks.deleteReturning.mockResolvedValue([{ id: 'record_1' }]);

      const response = await DELETE(
        new Request('https://solara.local/api/continuity?id=record_1', { method: 'DELETE' }),
      );
      const body = await response.json();

      expect(response.status).toBe(200);
      expect(body).toEqual({ success: true, data: { ok: true } });
      expect(mocks.deleteWhere).toHaveBeenCalledOnce();
    });

    it('rejeita id ausente sem chamar o banco', async () => {
      const response = await DELETE(
        new Request('https://solara.local/api/continuity', { method: 'DELETE' }),
      );

      expect(response.status).toBe(400);
      expect(mocks.deleteFn).not.toHaveBeenCalled();
    });

    it('retorna 404 quando o registro não existe ou é de outro sistema', async () => {
      mocks.deleteReturning.mockResolvedValue([]);

      const response = await DELETE(
        new Request('https://solara.local/api/continuity?id=record_other_tenant', {
          method: 'DELETE',
        }),
      );

      expect(response.status).toBe(404);
      expect(mocks.deleteWhere).toHaveBeenCalledOnce();
    });

    it('exige autenticação', async () => {
      mocks.requireSystemAuth.mockResolvedValue({
        error: Response.json({ success: false, error: 'Unauthorized' }, { status: 401 }),
      });

      const response = await DELETE(
        new Request('https://solara.local/api/continuity?id=record_1', { method: 'DELETE' }),
      );

      expect(response.status).toBe(401);
      expect(mocks.deleteFn).not.toHaveBeenCalled();
    });
  });
});
