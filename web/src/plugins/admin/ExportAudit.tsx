import { useMutation } from '@tanstack/react-query';
import { Button } from '../../ui/Button';
import { useToasts } from '../../ui/toasts';
import { exportAuditLog, type AuditFilters } from './api';

const exportName = 'audit-log.csv';

function saveFile(document: string, name: string) {
  const address = URL.createObjectURL(new Blob([document], { type: 'text/csv' }));
  const link = window.document.createElement('a');
  link.href = address;
  link.download = name;
  link.click();
  URL.revokeObjectURL(address);
}

export function ExportAudit({ filters }: { filters: AuditFilters }) {
  const showToast = useToasts((state) => state.show);
  const exportLog = useMutation({
    mutationFn: () => exportAuditLog(filters),
    onSuccess: (document) => {
      saveFile(document, exportName);
      showToast(`Saved ${exportName} with the entries that match the filters.`, 'ok');
    },
    onError: (error) => {
      showToast(error.message, 'err');
    },
  });

  return (
    <Button
      variant="primary"
      disabled={exportLog.isPending}
      onClick={() => {
        exportLog.mutate();
      }}
    >
      {exportLog.isPending ? 'Exporting' : 'Export CSV'}
    </Button>
  );
}
