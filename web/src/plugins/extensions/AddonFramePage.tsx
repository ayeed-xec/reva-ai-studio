import { useQuery } from '@tanstack/react-query';
import { useEffect, useRef, useState } from 'react';
import { useParams } from 'react-router';
import { NotFound } from '../../shell/NotFound';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { pagesQuery } from './api';
import { checkedRequest, isFrameRequest, refusedMessage, send } from './frameBridge';

const extensionIdPattern = /^[a-z][a-z0-9]{1,31}$/;

export default function AddonFramePage() {
  const { extensionId = '', '*': rest = '' } = useParams();
  const pages = useQuery(pagesQuery);
  const frame = useRef<HTMLIFrameElement>(null);
  const [problem, setProblem] = useState<string>();

  useEffect(() => {
    async function answer(event: MessageEvent) {
      const page = frame.current?.contentWindow;
      if (!page || event.source !== page || !isFrameRequest(event.data)) {
        return;
      }
      const request = checkedRequest(event.data, extensionId);
      if (request === undefined) {
        setProblem(refusedMessage);
        return;
      }
      const answered = await send(request);
      if ('html' in answered) {
        setProblem(undefined);
        page.postMessage({ kind: 'studio-ext-response', html: answered.html }, '*');
      } else {
        setProblem(answered.problem);
      }
    }
    const listener = (event: MessageEvent) => void answer(event);
    window.addEventListener('message', listener);
    return () => {
      window.removeEventListener('message', listener);
    };
  }, [extensionId]);

  if (!extensionIdPattern.test(extensionId)) {
    return <NotFound />;
  }
  const listed = pages.data?.filter((page) => page.extension_id === extensionId) ?? [];
  const title = listed.find((page) => page.path === `/${rest}`)?.label ?? listed[0]?.extension_name ?? 'Add-on';
  return (
    <div className="flex h-full flex-col gap-4">
      <PageHead title={title} actions={<ButtonLink to="/addons">Back to add-ons</ButtonLink>} />
      {problem === undefined ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {problem}
        </p>
      )}
      <iframe
        ref={frame}
        title={title}
        sandbox="allow-scripts allow-forms allow-popups allow-popups-to-escape-sandbox"
        src={`/api/ext/${extensionId}/${rest}`}
        className="min-h-[70vh] w-full flex-1 rounded-box border border-line bg-bg"
      />
    </div>
  );
}
