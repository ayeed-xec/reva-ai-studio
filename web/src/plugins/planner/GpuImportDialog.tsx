import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { StudioApiError } from '../../api/client';
import { Button } from '../../ui/Button';
import { Dialog, DialogActions } from '../../ui/Dialog';
import { Field, TextArea } from '../../ui/Field';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { ErrorState, LoadingState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { applyGpuImport, previewGpuImport, type GpuImportPreview } from './api';

type ClusterNode = GpuImportPreview['nodes'][number];

const problemTitles: Record<string, string> = {
  cluster_not_configured: 'Cluster access is not set up',
  cluster_unreachable: 'The cluster cannot be reached',
  cluster_unauthorized: 'The cluster refused the access token',
  cluster_forbidden: 'The cluster does not allow reading nodes',
  cluster_no_gpus: 'No GPU labels found in the cluster',
  cluster_unexpected: 'The cluster answer could not be read',
};

function problemOf(error: unknown): { title: string; detail: string } {
  const message = error instanceof Error ? error.message : 'The cluster could not be read.';
  const code = error instanceof StudioApiError ? error.code : undefined;
  return {
    title: (code === undefined ? undefined : problemTitles[code]) ?? 'The GPUs could not be read from the cluster',
    detail: `${message} You can still add GPUs by hand.`,
  };
}

function stateOf(node: { ready: boolean; cordoned: boolean }) {
  return (
    <span className="flex flex-wrap gap-1">
      <Pill tone={node.ready ? 'ok' : 'err'}>{node.ready ? 'Ready' : 'Not ready'}</Pill>
      {node.cordoned ? <Pill tone="warn">Cordoned</Pill> : null}
    </span>
  );
}

function toggled(list: readonly string[], id: string, on: boolean): string[] {
  return on ? [...list.filter((item) => item !== id), id] : list.filter((item) => item !== id);
}

function Choice({ label, checked, disabled = false, onChange }: { label: string; checked: boolean; disabled?: boolean; onChange: (on: boolean) => void }) {
  return (
    <input
      type="checkbox"
      aria-label={label}
      checked={checked}
      disabled={disabled}
      onChange={(event) => {
        onChange(event.target.checked);
      }}
    />
  );
}

function Review({ preview, onClose }: { preview: GpuImportPreview; onClose: () => void }) {
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const [add, setAdd] = useState(() => preview.added.filter((item) => item.importable).map((item) => item.id));
  const [update, setUpdate] = useState(() => preview.changed.map((item) => item.id));
  const [retire, setRetire] = useState<string[]>([]);
  const [reason, setReason] = useState('');
  const booked =
    preview.changed.filter((item) => update.includes(item.id)).reduce((sum, item) => sum + item.bookedTurns, 0) +
    preview.missing.filter((item) => retire.includes(item.id)).reduce((sum, item) => sum + item.bookedTurns, 0);
  const chosen = add.length + update.length + retire.length;
  const apply = useMutation({
    mutationFn: () =>
      applyGpuImport({ add, update, retire, overrideReason: reason.trim() === '' ? null : reason.trim() }),
    onSuccess: async (result) => {
      await queryClient.invalidateQueries({ queryKey: ['planner'] });
      showToast(
        `Imported: ${String(result.added.length)} added, ${String(result.updated.length)} updated, ${String(result.retired.length)} taken out of service. The import is recorded in the audit log.`,
        'ok',
      );
      onClose();
    },
  });
  const nothingToDo = preview.added.length + preview.changed.length + preview.missing.length === 0;
  return (
    <div className="flex flex-col gap-4">
      <p className="text-sm text-text">
        {`${String(preview.nodes.length)} GPU nodes found${preview.nodesWithoutGpus > 0 ? `, ${String(preview.nodesWithoutGpus)} nodes without GPUs skipped` : ''}. ${String(preview.unchanged)} GPUs already match the list.`}
      </p>
      <Table<ClusterNode>
        caption="GPU nodes in the cluster"
        rows={preview.nodes}
        rowKey={(node) => node.name}
        columns={[
          { header: 'Node', cell: (node) => node.name },
          { header: 'GPUs', numeric: true, cell: (node) => String(node.gpuCount) },
          { header: 'Model', cell: (node) => node.model ?? 'Not labelled' },
          { header: 'Memory', cell: (node) => (node.memoryGb === null ? 'Not labelled' : `${String(node.memoryGb)} GB`) },
          { header: 'State', cell: stateOf },
        ]}
      />
      {nothingToDo ? <p className="text-sm text-text">The GPU list already matches the cluster.</p> : null}
      {preview.added.length > 0 ? (
        <section aria-label="New GPUs" className="flex flex-col gap-2">
          <h3 className="text-sm font-semibold text-ink">New GPUs</h3>
          <p className="text-xs text-muted">New GPUs start unassigned. Choose their role on the GPU list after the import.</p>
          <Table
            caption="New GPUs"
            rows={preview.added}
            rowKey={(item) => item.id}
            columns={[
              {
                header: 'Import',
                cell: (item) => (
                  <Choice label={`Import ${item.id}`} checked={add.includes(item.id)} disabled={!item.importable} onChange={(on) => { setAdd(toggled(add, item.id, on)); }} />
                ),
              },
              { header: 'GPU', cell: (item) => `${item.id} (${item.node}, GPU ${String(item.gpuIndex)})` },
              { header: 'Memory', cell: (item) => (item.memoryGb === null ? 'Unknown' : `${String(item.memoryGb)} GB`) },
              { header: 'State', cell: stateOf },
              { header: 'Note', cell: (item) => item.note ?? '' },
            ]}
          />
        </section>
      ) : null}
      {preview.changed.length > 0 ? (
        <section aria-label="Changed GPUs" className="flex flex-col gap-2">
          <h3 className="text-sm font-semibold text-ink">Changed memory</h3>
          <Table
            caption="Changed GPUs"
            rows={preview.changed}
            rowKey={(item) => item.id}
            columns={[
              {
                header: 'Update',
                cell: (item) => (
                  <Choice label={`Update ${item.id}`} checked={update.includes(item.id)} onChange={(on) => { setUpdate(toggled(update, item.id, on)); }} />
                ),
              },
              { header: 'GPU', cell: (item) => item.id },
              { header: 'Memory', cell: (item) => `${String(item.memoryGb)} GB to ${String(item.clusterMemoryGb)} GB` },
              { header: 'Confirmed turns', numeric: true, cell: (item) => String(item.bookedTurns) },
              { header: 'State', cell: stateOf },
            ]}
          />
        </section>
      ) : null}
      {preview.missing.length > 0 ? (
        <section aria-label="Missing GPUs" className="flex flex-col gap-2">
          <h3 className="text-sm font-semibold text-ink">Not in the cluster</h3>
          <p className="text-xs text-muted">Nothing is deleted. A ticked GPU is taken out of service and keeps its history.</p>
          <Table
            caption="Missing GPUs"
            rows={preview.missing}
            rowKey={(item) => item.id}
            columns={[
              {
                header: 'Take out of service',
                cell: (item) => (
                  <Choice label={`Take ${item.id} out of service`} checked={retire.includes(item.id)} onChange={(on) => { setRetire(toggled(retire, item.id, on)); }} />
                ),
              },
              { header: 'GPU', cell: (item) => `${item.id} (${item.node}, GPU ${String(item.gpuIndex)})` },
              { header: 'Why', cell: (item) => item.reason },
              { header: 'Confirmed turns', numeric: true, cell: (item) => String(item.bookedTurns) },
            ]}
          />
        </section>
      ) : null}
      {booked > 0 ? (
        <Field
          label="Reason for the override"
          hint={`The chosen changes touch ${String(booked)} confirmed turns. The turns are kept, the students and mentors are told, and the reason is recorded.`}
        >
          {(control) => (
            <TextArea {...control} required value={reason} onChange={(event) => { setReason(event.target.value); }} />
          )}
        </Field>
      ) : null}
      {apply.isError ? (
        <p role="alert" className="text-sm text-err">
          {apply.error instanceof Error ? apply.error.message : 'The import could not be applied.'}
        </p>
      ) : null}
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button
          variant="primary"
          busy={apply.isPending}
          disabled={chosen === 0 || (booked > 0 && reason.trim() === '')}
          onClick={() => {
            apply.mutate();
          }}
        >
          Apply
        </Button>
      </DialogActions>
    </div>
  );
}

export function GpuImportDialog({ onClose }: { onClose: () => void }) {
  const preview = useQuery({
    queryKey: ['planner', 'gpu-import'],
    queryFn: previewGpuImport,
    retry: false,
    staleTime: 0,
    gcTime: 0,
  });
  return (
    <Dialog
      title="Import GPUs from the cluster"
      description="Review what the cluster reports before anything changes."
      onClose={onClose}
      wide
    >
      {preview.isPending ? <LoadingState label="Reading the cluster nodes" /> : null}
      {preview.isError ? (
        <>
          <ErrorState
            {...problemOf(preview.error)}
            onRetry={() => {
              void preview.refetch();
            }}
          />
          <DialogActions>
            <Button onClick={onClose}>Close</Button>
          </DialogActions>
        </>
      ) : null}
      {preview.isSuccess ? <Review preview={preview.data} onClose={onClose} /> : null}
    </Dialog>
  );
}
