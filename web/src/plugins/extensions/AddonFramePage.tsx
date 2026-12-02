import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import { NotFound } from '../../shell/NotFound';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { pagesQuery } from './api';

const extensionIdPattern = /^[a-z][a-z0-9]{1,31}$/;

export default function AddonFramePage() {
  const { extensionId = '', '*': rest = '' } = useParams();
  const pages = useQuery(pagesQuery);
  if (!extensionIdPattern.test(extensionId)) {
    return <NotFound />;
  }
  const listed = pages.data?.filter((page) => page.extension_id === extensionId) ?? [];
  const title = listed.find((page) => page.path === `/${rest}`)?.label ?? listed[0]?.extension_name ?? 'Add-on';
  return (
    <div className="flex h-full flex-col gap-4">
      <PageHead title={title} actions={<ButtonLink to="/addons">Back to add-ons</ButtonLink>} />
      <iframe
        title={title}
        sandbox="allow-scripts allow-forms"
        src={`/api/ext/${extensionId}/${rest}`}
        className="min-h-[70vh] w-full flex-1 rounded-box border border-line bg-bg"
      />
    </div>
  );
}
