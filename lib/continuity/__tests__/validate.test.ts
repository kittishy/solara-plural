import { describe, expect, it } from 'vitest';
import {
  CONTINUITY_KINDS,
  CONTINUITY_LIMITS,
  validateContinuityCreate,
  validateContinuityPatch,
} from '../validate';

describe('continuity validation', () => {
  const base = { kind: 'handoff', title: 'Troca de turno' };

  it('aceita todos os kinds previstos', () => {
    expect(CONTINUITY_KINDS).toHaveLength(29);
    for (const kind of CONTINUITY_KINDS) {
      const result = validateContinuityCreate({ kind, title: 'Registro' });
      expect(result.ok).toBe(true);
    }
  });

  it('normaliza campos opcionais e preserva acentos em PT-BR', () => {
    const result = validateContinuityCreate({
      kind: 'memory',
      title: '  Memória da manhã — revisão  ',
      body: '  Conteúdo com coração e atenção.  ',
      memberId: ' member_1 ',
      date: '2026-12-16T09:30:00-03:00',
      extra: { humor: 'tranquilo', tags: ['presença', 'café'] },
    });

    expect(result).toEqual({
      ok: true,
      value: {
        kind: 'memory',
        title: 'Memória da manhã — revisão',
        body: 'Conteúdo com coração e atenção.',
        memberId: 'member_1',
        date: '2026-12-16T09:30:00-03:00',
        extra: { humor: 'tranquilo', tags: ['presença', 'café'] },
      },
    });
  });

  it('aplica padrões para body, memberId, date e extra', () => {
    const result = validateContinuityCreate(base);
    expect(result).toEqual({
      ok: true,
      value: {
        kind: 'handoff',
        title: 'Troca de turno',
        body: '',
        memberId: null,
        date: null,
        extra: {},
      },
    });
  });

  it.each([
    ['kind ausente', { title: 'Ok' }],
    ['kind desconhecido', { kind: 'unknown', title: 'Ok' }],
    ['kind não-string', { kind: 42, title: 'Ok' }],
    ['title ausente', { kind: 'context' }],
    ['title vazio', { kind: 'context', title: '   ' }],
    ['title não-string', { kind: 'context', title: 99 }],
    ['title grande demais', { kind: 'context', title: 'a'.repeat(CONTINUITY_LIMITS.titleMax + 1) }],
    ['body não-string', { kind: 'context', title: 'Ok', body: { texto: 'nope' } }],
    ['body grande demais', { kind: 'context', title: 'Ok', body: 'b'.repeat(CONTINUITY_LIMITS.bodyMax + 1) }],
    ['memberId não-string', { kind: 'context', title: 'Ok', memberId: 12 }],
    ['memberId grande demais', { kind: 'context', title: 'Ok', memberId: 'm'.repeat(CONTINUITY_LIMITS.idMax + 1) }],
  ])('rejeita %s', (_label, input) => {
    const result = validateContinuityCreate(input as Record<string, unknown>);
    expect(result.ok).toBe(false);
  });

  it.each([
    '2026-12-16',
    '2026-12-16T10:30',
    '2026-12-16T10:30:00',
    '2026-12-16T10:30:00.000Z',
    '2026-12-16T10:30:00-03:00',
    '2024-02-29T23:59:59+00:00',
  ])('aceita data ISO válida %s', (date) => {
    const result = validateContinuityCreate({ ...base, date });
    expect(result.ok).toBe(true);
    if (result.ok) expect(result.value.date).toBe(date);
  });

  it.each([
    'not-a-date',
    '16/12/2026',
    '2026-02-30',
    '2025-02-29',
    '2026-12-16T25:00:00Z',
    '2026-12-16T10:61:00Z',
    '2026-12-16T10:30:00+25:00',
    '2026-12-16T10:30:00Zextra',
    'x'.repeat(CONTINUITY_LIMITS.dateMax + 1),
    123,
  ])('rejeita data inválida %s', (date) => {
    const result = validateContinuityCreate({ ...base, date });
    expect(result.ok).toBe(false);
  });

  it('trata date vazia ou nula como null', () => {
    for (const date of [null, '', '   ']) {
      const result = validateContinuityCreate({ ...base, date });
      expect(result.ok).toBe(true);
      if (result.ok) expect(result.value.date).toBeNull();
    }
  });

  it('trata memberId vazio como null', () => {
    const result = validateContinuityCreate({ ...base, memberId: '   ' });
    expect(result.ok).toBe(true);
    if (result.ok) expect(result.value.memberId).toBeNull();
  });

  it('aceita extra com dados JSON simples aninhados', () => {
    const extra = {
      texto: 'ação',
      numero: 3,
      booleano: true,
      nulo: null,
      lista: [1, 'dois', { interno: ['ok'] }],
      objeto: { chave: 'valor' },
    };
    const result = validateContinuityCreate({ ...base, extra });
    expect(result.ok).toBe(true);
    if (result.ok) expect(result.value.extra).toEqual(extra);
  });

  it('rejeita extra não-plano ou com dados não serializáveis', () => {
    expect(validateContinuityCreate({ ...base, extra: ['lista'] }).ok).toBe(false);
    expect(validateContinuityCreate({ ...base, extra: 'texto' }).ok).toBe(false);
    expect(validateContinuityCreate({ ...base, extra: { n: Number.NaN } }).ok).toBe(false);
    expect(validateContinuityCreate({ ...base, extra: { n: Number.POSITIVE_INFINITY } }).ok).toBe(false);
    expect(validateContinuityCreate({ ...base, extra: { fn: () => true } }).ok).toBe(false);
    expect(validateContinuityCreate({ ...base, extra: { quando: new Date() } }).ok).toBe(false);
  });

  it('rejeita chaves perigosas em extra sem poluir protótipos', () => {
    const dangerous = JSON.parse('{"__proto__":{"polluted":true}}');
    const result = validateContinuityCreate({ ...base, extra: dangerous });
    expect(result.ok).toBe(false);
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();

    expect(validateContinuityCreate({ ...base, extra: { constructor: 'x' } }).ok).toBe(false);
    expect(validateContinuityCreate({ ...base, extra: { nested: { prototype: 'x' } } }).ok).toBe(false);
  });

  it('limita profundidade de extra', () => {
    let nested: Record<string, unknown> = { fim: true };
    for (let i = 0; i <= CONTINUITY_LIMITS.extraDepthMax; i += 1) {
      nested = { nivel: nested };
    }
    expect(validateContinuityCreate({ ...base, extra: nested }).ok).toBe(false);

    let within: Record<string, unknown> = { fim: true };
    for (let i = 0; i < CONTINUITY_LIMITS.extraDepthMax; i += 1) {
      within = { nivel: within };
    }
    expect(validateContinuityCreate({ ...base, extra: within }).ok).toBe(true);
  });

  it('limita tamanho serializado, strings, chaves e listas de extra', () => {
    expect(
      validateContinuityCreate({
        ...base,
        extra: { grande: 'a'.repeat(CONTINUITY_LIMITS.extraJsonMax) },
      }).ok,
    ).toBe(false);

    expect(
      validateContinuityCreate({
        ...base,
        extra: { texto: 'a'.repeat(CONTINUITY_LIMITS.extraStringMax + 1) },
      }).ok,
    ).toBe(false);

    const manyKeys: Record<string, number> = {};
    for (let i = 0; i <= CONTINUITY_LIMITS.extraKeysMax; i += 1) manyKeys[`k${i}`] = i;
    expect(validateContinuityCreate({ ...base, extra: manyKeys }).ok).toBe(false);

    expect(
      validateContinuityCreate({
        ...base,
        extra: { lista: Array.from({ length: CONTINUITY_LIMITS.extraArrayMax + 1 }, () => 1) },
      }).ok,
    ).toBe(false);
  });

  it('trata extra nulo/ausente como objeto vazio', () => {
    for (const extra of [undefined, null]) {
      const result = validateContinuityCreate({ ...base, extra });
      expect(result.ok).toBe(true);
      if (result.ok) expect(result.value.extra).toEqual({});
    }
  });

  describe('patch', () => {
    it('valida id e retorna apenas os campos presentes', () => {
      const result = validateContinuityPatch({
        id: ' record_1 ',
        title: '  Título novo com acentuação  ',
        extra: { etapa: 'final' },
        systemId: 'ignorado',
      });

      expect(result).toEqual({
        ok: true,
        value: {
          id: 'record_1',
          fields: {
            title: 'Título novo com acentuação',
            extra: { etapa: 'final' },
          },
        },
      });
    });

    it('rejeita id ausente, vazio ou inválido', () => {
      expect(validateContinuityPatch({ title: 'Ok' }).ok).toBe(false);
      expect(validateContinuityPatch({ id: '   ', title: 'Ok' }).ok).toBe(false);
      expect(validateContinuityPatch({ id: 123, title: 'Ok' }).ok).toBe(false);
      expect(validateContinuityPatch({ id: 'r'.repeat(CONTINUITY_LIMITS.idMax + 1), title: 'Ok' }).ok).toBe(false);
    });

    it('rejeita patch sem campos atualizáveis', () => {
      expect(validateContinuityPatch({ id: 'record_1' }).ok).toBe(false);
      expect(validateContinuityPatch({ id: 'record_1', systemId: 'system_b' }).ok).toBe(false);
    });

    it('valida cada campo presente no patch', () => {
      expect(validateContinuityPatch({ id: 'r1', kind: 'nope' }).ok).toBe(false);
      expect(validateContinuityPatch({ id: 'r1', title: '' }).ok).toBe(false);
      expect(validateContinuityPatch({ id: 'r1', body: 10 }).ok).toBe(false);
      expect(validateContinuityPatch({ id: 'r1', date: '31/12/2026' }).ok).toBe(false);
      expect(validateContinuityPatch({ id: 'r1', extra: [] }).ok).toBe(false);
    });

    it('permite limpar date e memberId com null', () => {
      const result = validateContinuityPatch({
        id: 'r1',
        date: null,
        memberId: null,
        body: '',
      });
      expect(result).toEqual({
        ok: true,
        value: {
          id: 'r1',
          fields: { date: null, memberId: null, body: '' },
        },
      });
    });
  });
});
