import { db } from '@/lib/db';
import { systems } from '@/lib/db/schema';
import { requireAuth, err, ok, parseJsonRecord } from '@/lib/api/helpers';
import { createDeletionWindow, deletionWindowExpired } from '@/lib/account-deletion';
import { and, eq, gt, isNull, or } from 'drizzle-orm';
import { revalidatePath } from 'next/cache';

function normalizeEmail(value: unknown): string {
  return typeof value === 'string' ? value.trim().toLowerCase() : '';
}

// DELETE /api/account/deletion
// Schedules deletion with a 72-hour recovery window. It does not immediately remove data.
export async function DELETE(request: Request) {
  const auth = await requireAuth();
  if (auth.error) return auth.error;

  const parsed = await parseJsonRecord(request);
  if (parsed.error) return parsed.error;
  const body = parsed.data;

  const system = await db.query.systems.findFirst({
    columns: {
      id: true,
      email: true,
      deletionRequestedAt: true,
      deletionScheduledFor: true,
    },
    where: eq(systems.id, auth.systemId),
  });

  if (!system) return err('Account not found.', 404);

  if (system.deletionRequestedAt && system.deletionScheduledFor) {
    return ok({
      deletionRequestedAt: system.deletionRequestedAt,
      deletionScheduledFor: system.deletionScheduledFor,
      alreadyScheduled: true,
    });
  }

  if (normalizeEmail(body.confirmEmail) !== system.email.toLowerCase()) {
    return err('Type your account email to confirm deletion scheduling.', 400);
  }

  if (body.acknowledgeRecoveryWindow !== true) {
    return err('Please acknowledge the 72-hour recovery window before scheduling deletion.', 400);
  }

  const window = createDeletionWindow();
  const updated = await db
    .update(systems)
    .set({
      deletionRequestedAt: window.requestedAt,
      deletionScheduledFor: window.scheduledFor,
      updatedAt: new Date(),
    })
    .where(eq(systems.id, auth.systemId))
    .returning({
      deletionRequestedAt: systems.deletionRequestedAt,
      deletionScheduledFor: systems.deletionScheduledFor,
    });

  revalidatePath('/settings');

  return ok(updated[0]);
}

// POST /api/account/deletion
// Cancels a scheduled deletion inside the recovery window. Once the window
// has ended the purge cron owns the account — canceling then would silently
// resurrect an account already due for deletion.
export async function POST() {
  const auth = await requireAuth();
  if (auth.error) return auth.error;

  const now = new Date();
  const system = await db.query.systems.findFirst({
    columns: { deletionScheduledFor: true },
    where: eq(systems.id, auth.systemId),
  });

  if (!system) return err('Account not found.', 404);
  if (deletionWindowExpired(system.deletionScheduledFor, now)) {
    return err('The recovery window has ended. Deletion can no longer be canceled.', 410);
  }

  const updated = await db
    .update(systems)
    .set({
      deletionRequestedAt: null,
      deletionScheduledFor: null,
      updatedAt: now,
    })
    .where(and(
      eq(systems.id, auth.systemId),
      or(
        isNull(systems.deletionScheduledFor),
        gt(systems.deletionScheduledFor, now),
      ),
    ))
    .returning({
      id: systems.id,
      deletionRequestedAt: systems.deletionRequestedAt,
      deletionScheduledFor: systems.deletionScheduledFor,
    });

  if (!updated.length) {
    return err('The recovery window has ended. Deletion can no longer be canceled.', 410);
  }

  revalidatePath('/settings');
  return ok(updated[0]);
}