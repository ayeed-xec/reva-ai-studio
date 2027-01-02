import { Icon } from '../../ui/Icon';
import { LabCover } from '../../ui/LabCover';

export function CoverThumb({ cover, title }: { cover: string | null; title: string }) {
  return cover === null ? (
    <span aria-hidden="true" className="flex size-full items-center justify-center bg-side text-muted">
      <Icon name="flask" size={20} />
    </span>
  ) : (
    <LabCover key={cover} lab={cover} title={title} />
  );
}
