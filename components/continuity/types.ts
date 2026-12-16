/**
 * Shared contract for the Continuidade panels.
 *
 * The database stores every continuity record in one generic shape; each
 * feature narrows `kind` and keeps its own fields inside `extra`. Keeping the
 * type here lets Messages and Organize stay decoupled while sharing the same
 * create/update/remove callbacks.
 */
export type RecordItem = {
  id: string;
  kind: string;
  title: string;
  body: string;
  memberId: string | null;
  date: string | null;
  extra: Record<string, unknown>;
  createdAt: string;
  updatedAt: string;
};

export type ItemInput = Pick<RecordItem, "kind" | "title"> &
  Partial<Pick<RecordItem, "body" | "memberId" | "date" | "extra">>;

export type PanelMember = {
  id: string;
  name: string;
  color?: string | null;
};

export type PanelProps = {
  items: RecordItem[];
  members: PanelMember[];
  frontIds: string[];
  create: (input: ItemInput) => Promise<void>;
  update: (id: string, input: Partial<ItemInput>) => Promise<void>;
  remove: (id: string) => Promise<void>;
};
