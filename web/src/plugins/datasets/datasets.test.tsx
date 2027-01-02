import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ShellNav } from '../../api/client';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { Dataset, DatasetDetail, DatasetList, OneDriveStatus, Storage } from './api';

const mineId = '0193a1c4-5b6e-7c00-8d00-000000000d01';
const revaId = '0193a1c4-5b6e-7c00-8d00-000000000d02';
const othersId = '0193a1c4-5b6e-7c00-8d00-000000000d03';
const uploadId = '0193a1c4-5b6e-7c00-8d00-000000000d10';
const GIB = 1024 ** 3;

const nav: ShellNav = {
  person: { display_name: 'Diya Patel', roles: ['Student'] },
  sections: [
    { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
    { title: 'Learn', entries: [{ plugin: 'datasets', path: '/datasets', label: 'Datasets' }] },
  ],
};

const adminNav: ShellNav = {
  person: { display_name: 'Lab Admin', roles: ['Admin'] },
  sections: [
    { title: 'Administration', entries: [{ plugin: 'datasets', path: '/admin/datasets', label: 'Dataset storage' }] },
  ],
};

function person(permissions: string[]) {
  return serveApi('/api/auth/me', {
    id: '0190c4a2-3333-7000-8000-000000000003',
    display_name: 'Diya Patel',
    roles: ['Student'],
    permissions,
    everywhere: permissions,
    labs: [],
    batches: [],
  });
}

function dataset(changes: Partial<Dataset>): Dataset {
  return {
    id: mineId,
    slug: 'kannada-reviews',
    name: 'Kannada reviews',
    description: 'Movie reviews with a star rating',
    source: 'Collected in class',
    licence: null,
    kind: 'private',
    personal_data: false,
    owner: 'Diya Patel',
    you: { mine: true, can_hide: false },
    hidden: false,
    hidden_reason: null,
    version: 1,
    bytes: 40960,
    files: 1,
    format: 'csv',
    in_notebook: false,
    aidaptiv: { marked: false, can_mark: false },
    notebook_path: '~/datasets/kannada-reviews/',
    batches: [],
    created_at: '2026-12-01T08:00:00Z',
    updated_at: '2026-12-01T08:00:00Z',
    ...changes,
  };
}

const storage: Storage = {
  used_bytes: GIB / 2,
  limit_bytes: 2 * GIB,
  base_gib: 2,
  extra_gib: 0,
  max_file_bytes: 2 * GIB,
  requests: [],
};

const list: DatasetList = {
  datasets: [
    dataset({}),
    dataset({
      id: revaId,
      slug: 'imagenet-mini',
      name: 'ImageNet mini',
      kind: 'reva',
      licence: 'Research use only',
      owner: 'AI Lab',
      you: { mine: false, can_hide: false },
      format: 'images',
      bytes: 3 * GIB,
    }),
    dataset({
      id: othersId,
      slug: 'quiz-answers',
      name: 'Quiz answers',
      kind: 'shared',
      licence: 'CC BY 4.0',
      owner: 'Aarav Sharma',
      you: { mine: false, can_hide: false },
    }),
  ],
  storage,
};

const notConnected: OneDriveStatus = { state: 'not_connected', drive_owner: null, connected_at: null };

function detail(changes: Partial<Dataset> = {}): DatasetDetail {
  return {
    dataset: dataset(changes),
    versions: [
      { version: 1, bytes: 40960, files: 1, format: 'csv', origin: 'upload', created_at: '2026-12-01T08:00:00Z', gpu: null },
    ],
    history: [],
    gpu: null,
    aidaptiv: null,
    can_retry_sync: false,
  };
}

const preview = {
  format: 'csv',
  files: [{ name: 'reviews.csv', bytes: 40960 }],
  file_count: 1,
  table: { file: 'reviews.csv', columns: ['review', 'stars'], rows: [['Chennagide', '5']] },
  images: [],
  note: null,
};

afterEach(() => {
  vi.restoreAllMocks();
});

describe('the datasets page', () => {
  it('sorts_shared_reva_mine_and_others_into_tabs_and_shows_storage', async () => {
    server.use(person(['datasets.use']), serveApi('/api/datasets/datasets', list), serveApi('/api/datasets/onedrive', notConnected));
    const { user } = renderStudio({ plugins, nav, path: '/datasets' });

    const reva = await screen.findByRole('table', { name: 'Datasets' });
    expect(reva).toHaveTextContent('ImageNet mini');
    expect(reva).not.toHaveTextContent('Kannada reviews');
    await user.click(screen.getByRole('tab', { name: 'Mine' }));
    expect(screen.getByRole('table', { name: 'Datasets' })).toHaveTextContent('Kannada reviews');
    expect(screen.getByRole('table', { name: 'Datasets' })).toHaveTextContent('Private (only me)');
    await user.click(screen.getByRole('tab', { name: 'Shared by others' }));
    expect(screen.getByRole('table', { name: 'Datasets' })).toHaveTextContent('Quiz answers');
    expect(screen.getByText(/You use/)).toHaveTextContent('You use 512.0 MB of 2.0 GB.');
    expect(screen.getByRole('meter', { name: 'Storage used' })).toBeInTheDocument();
  });

  it('asks_for_more_storage_with_a_reason', async () => {
    let asked: unknown;
    server.use(
      person(['datasets.use']),
      serveApi('/api/datasets/datasets', list),
      serveApi('/api/datasets/onedrive', notConnected),
      http.post('*/api/datasets/storage/requests', async ({ request }) => {
        asked = await request.json();
        return HttpResponse.json({ id: uploadId }, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/datasets' });

    await user.click(await screen.findByRole('button', { name: 'Ask for more storage' }));
    const form = screen.getByRole('form', { name: 'Ask for more storage' });
    await user.clear(within(form).getByRole('spinbutton', { name: 'Extra storage in GB' }));
    await user.type(within(form).getByRole('spinbutton', { name: 'Extra storage in GB' }), '20');
    await user.type(within(form).getByRole('textbox', { name: 'What it is for' }), 'Final-year project images');
    await user.click(within(form).getByRole('button', { name: 'Send the request' }));

    expect(await screen.findByText(/Your request is with the AI Lab administrators/)).toBeInTheDocument();
    expect(asked).toEqual({ gib: 20, reason: 'Final-year project images' });
  });

  it('tells_the_person_how_the_onedrive_connection_went', async () => {
    server.use(
      person(['datasets.use']),
      serveApi('/api/datasets/datasets', list),
      serveApi('/api/datasets/onedrive', notConnected),
    );
    renderStudio({ plugins, nav, path: '/datasets?onedrive=refused' });

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Microsoft did not give the studio access to your OneDrive, so nothing was connected.',
    );
  });
});

describe('adding a dataset', () => {
  it('sends_each_file_to_the_studio_then_saves_the_details', async () => {
    const sent: string[] = [];
    let created: unknown;
    server.use(
      person(['datasets.use']),
      http.post('*/api/datasets/uploads', () =>
        HttpResponse.json({ id: uploadId, left_bytes: GIB, max_file_bytes: GIB }, { status: 201 }),
      ),
      http.put(`*/api/datasets/uploads/${uploadId}/files/:name`, async ({ request, params }) => {
        sent.push(`${String(params.name)}:${await request.text()}`);
        return HttpResponse.json({ bytes: 12 }, { status: 201 });
      }),
      http.post('*/api/datasets/datasets', async ({ request }) => {
        created = await request.json();
        return HttpResponse.json({ id: mineId, slug: 'kannada-reviews' }, { status: 201 });
      }),
      serveApi(`/api/datasets/datasets/${mineId}`, detail()),
      serveApi(`/api/datasets/datasets/${mineId}/preview`, preview),
    );
    const { user, router } = renderStudio({ plugins, nav, path: '/datasets/new' });

    const form = await screen.findByRole('form', { name: 'Add a dataset' });
    await user.upload(within(form).getByLabelText('Files'), new File(['review,stars'], 'reviews.csv', { type: 'text/csv' }));
    await user.type(within(form).getByRole('textbox', { name: 'Name' }), 'Kannada reviews');
    await user.click(within(form).getByRole('button', { name: 'Save the dataset' }));

    expect(await screen.findByRole('heading', { name: 'Kannada reviews', level: 1 })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe(`/datasets/${mineId}`);
    expect(sent).toEqual(['reviews.csv:review,stars']);
    expect(created).toEqual({
      upload_id: uploadId,
      name: 'Kannada reviews',
      description: '',
      source: '',
      licence: null,
      kind: 'private',
      personal_data: false,
      batch_ids: [],
    });
  });

  it('keeps_a_dataset_with_personal_data_private', async () => {
    server.use(person(['datasets.use']));
    const { user } = renderStudio({ plugins, nav, path: '/datasets/new' });

    const form = await screen.findByRole('form', { name: 'Add a dataset' });
    await user.click(within(form).getByRole('radio', { name: 'Shared with everyone at REVA' }));
    expect(within(form).getByRole('textbox', { name: 'Licence' })).toBeRequired();
    await user.click(within(form).getByRole('checkbox', { name: 'Contains personal data' }));

    expect(within(form).getByRole('radio', { name: 'Private (only me)' })).toBeChecked();
    expect(within(form).getByRole('radio', { name: 'Shared with everyone at REVA' })).toBeDisabled();
    expect(within(form).getByText('Sharing is off because the dataset contains personal data.')).toBeInTheDocument();
    expect(within(form).getByRole('textbox', { name: 'Licence' })).not.toBeRequired();
  });

  it('offers_shared_reva_only_to_people_who_may_publish', async () => {
    server.use(person(['datasets.use']));
    renderStudio({ plugins, nav, path: '/datasets/new' });
    const form = await screen.findByRole('form', { name: 'Add a dataset' });
    expect(within(form).queryByRole('radio', { name: 'AI Lab library' })).not.toBeInTheDocument();
  });

  it('asks_where_the_files_are_and_offers_kaggle_only_to_people_who_may_use_it', async () => {
    server.use(person(['datasets.use']));
    const { user } = renderStudio({ plugins, nav, path: '/datasets/new' });

    const sources = await screen.findByRole('group', { name: 'Where are the files?' });
    expect(within(sources).getAllByRole('radio').map((radio) => radio.parentElement?.textContent)).toEqual([
      'Files from this computer',
      'OneDrive',
    ]);
    expect(screen.getByRole('form', { name: 'Add a dataset' })).toBeInTheDocument();
    await user.click(within(sources).getByRole('radio', { name: 'OneDrive' }));
    expect(screen.queryByRole('form', { name: 'Add a dataset' })).not.toBeInTheDocument();
  });

  it('lets_faculty_share_with_chosen_batches', async () => {
    const batchId = '0193a1c4-5b6e-7c00-8d00-0000000000e1';
    server.use(
      person(['datasets.use', 'datasets.publish']),
      serveApi('/api/people/teaching/cohorts', {
        cohorts: [{ id: batchId, name: 'BTech AI 2026 A', programme: null, year_of_study: 3, enrolled: 60, faculty: [] }],
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/datasets/new' });

    const form = await screen.findByRole('form', { name: 'Add a dataset' });
    await user.click(await within(form).findByRole('radio', { name: 'AI Lab library' }));
    expect(await within(form).findByRole('checkbox', { name: 'BTech AI 2026 A' })).toBeInTheDocument();
  });
});

describe('one dataset', () => {
  it('shows_the_first_rows_and_adds_it_to_the_notebook', async () => {
    let added = false;
    server.use(
      person(['datasets.use']),
      serveApi(`/api/datasets/datasets/${mineId}`, detail()),
      serveApi(`/api/datasets/datasets/${mineId}/preview`, preview),
      http.put(`*/api/datasets/datasets/${mineId}/notebook`, () => {
        added = true;
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: `/datasets/${mineId}` });

    const rows = await screen.findByRole('table', { name: 'First rows of reviews.csv' });
    expect(rows).toHaveTextContent('Chennagide');
    expect(screen.getAllByText('~/datasets/kannada-reviews/').length).toBeGreaterThan(0);
    await user.click(screen.getByRole('button', { name: 'Add to notebook' }));

    expect(
      await screen.findByText('Kannada reviews will be at ~/datasets/kannada-reviews/ the next time your notebook server starts.'),
    ).toBeInTheDocument();
    expect(added).toBe(true);
  });

  it('asks_before_deleting_a_dataset_and_deletes_only_on_confirm', async () => {
    let deleted = 0;
    server.use(
      person(['datasets.use']),
      serveApi(`/api/datasets/datasets/${mineId}`, detail()),
      serveApi(`/api/datasets/datasets/${mineId}/preview`, preview),
      http.delete(`*/api/datasets/datasets/${mineId}`, () => {
        deleted += 1;
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user, router } = renderStudio({ plugins, nav, path: `/datasets/${mineId}` });

    await user.click(await screen.findByRole('button', { name: 'Delete' }));
    let dialog = await screen.findByRole('dialog', { name: 'Delete Kannada reviews?' });
    await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(deleted).toBe(0);

    await user.click(screen.getByRole('button', { name: 'Delete' }));
    dialog = await screen.findByRole('dialog', { name: 'Delete Kannada reviews?' });
    await user.click(within(dialog).getByRole('button', { name: 'Delete' }));
    await waitFor(() => {
      expect(router.state.location.pathname).toBe('/datasets');
    });
    expect(deleted).toBe(1);
  });

  it('refuses_a_file_over_the_limit_before_sending_it', async () => {
    let sent = false;
    server.use(
      person(['datasets.use']),
      serveApi(`/api/datasets/datasets/${mineId}`, detail()),
      serveApi(`/api/datasets/datasets/${mineId}/preview`, preview),
      http.post('*/api/datasets/uploads', () =>
        HttpResponse.json({ id: uploadId, left_bytes: GIB, max_file_bytes: 2 }, { status: 201 }),
      ),
      http.delete(`*/api/datasets/uploads/${uploadId}`, () => new HttpResponse(null, { status: 204 })),
      http.put(`*/api/datasets/uploads/${uploadId}/files/:name`, () => {
        sent = true;
        return HttpResponse.json({ bytes: 3 }, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: `/datasets/${mineId}` });

    await user.upload(await screen.findByLabelText('Upload a new version'), new File(['a,b'], 'reviews.csv'));
    await user.click(screen.getByRole('button', { name: 'Save as a new version' }));

    expect(await screen.findByText('reviews.csv is 3 bytes. One file may be up to 2 bytes.')).toBeInTheDocument();
    expect(sent).toBe(false);
  });

  it('saves_a_reupload_as_a_new_version', async () => {
    let version: unknown;
    server.use(
      person(['datasets.use']),
      serveApi(`/api/datasets/datasets/${mineId}`, detail()),
      serveApi(`/api/datasets/datasets/${mineId}/preview`, preview),
      http.post('*/api/datasets/uploads', () =>
        HttpResponse.json({ id: uploadId, left_bytes: GIB, max_file_bytes: GIB }, { status: 201 }),
      ),
      http.put(`*/api/datasets/uploads/${uploadId}/files/:name`, () => HttpResponse.json({ bytes: 3 }, { status: 201 })),
      http.post(`*/api/datasets/datasets/${mineId}/versions`, async ({ request }) => {
        version = await request.json();
        return HttpResponse.json({ version: 2 }, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: `/datasets/${mineId}` });

    await user.upload(await screen.findByLabelText('Upload a new version'), new File(['a,b'], 'reviews.csv'));
    await user.click(screen.getByRole('button', { name: 'Save as a new version' }));

    expect(await screen.findByText('Saved as version 2. Earlier versions are kept.')).toBeInTheDocument();
    expect(version).toEqual({ upload_id: uploadId });
  });

  it('says_when_the_dataset_is_ready_for_gpu_jobs_and_offers_try_again', async () => {
    let retried = false;
    const failed = {
      status: 'failed' as const,
      words: 'The copy to the GPU cluster failed several times. Press Try again, or ask an admin to look at the reason.',
      reason: 'the claim is full',
      path: null,
    };
    server.use(
      person(['datasets.use']),
      serveApi(`/api/datasets/datasets/${mineId}`, { ...detail(), gpu: failed, can_retry_sync: true }),
      serveApi(`/api/datasets/datasets/${mineId}/preview`, preview),
      http.post(`*/api/datasets/datasets/${mineId}/sync/retry`, () => {
        retried = true;
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: `/datasets/${mineId}` });

    expect(await screen.findByText(failed.words)).toBeInTheDocument();
    expect(screen.getByText('Reason: the claim is full')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Try again' }));

    expect(await screen.findByText('The copy of Kannada reviews is being tried again.')).toBeInTheDocument();
    expect(retried).toBe(true);
  });

  it('offers_aidaptiv_for_shared_datasets_and_says_why_private_ones_cannot_go', async () => {
    let marked = false;
    const shared = detail({ kind: 'shared', licence: 'CC BY 4.0', aidaptiv: { marked: false, can_mark: true } });
    server.use(
      person(['datasets.use', 'datasets.store_more']),
      serveApi(`/api/datasets/datasets/${mineId}`, {
        ...shared,
        gpu: { status: 'ready', words: 'Ready for GPU jobs', reason: null, path: null },
      }),
      serveApi(`/api/datasets/datasets/${mineId}/preview`, preview),
      http.put(`*/api/datasets/datasets/${mineId}/aidaptiv`, () => {
        marked = true;
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: `/datasets/${mineId}` });

    expect(await screen.findByText('Ready for GPU jobs')).toBeInTheDocument();
    expect(screen.getByText(/Everyone who uses aiDAPTIV sees the same dataset folder/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Use in aiDAPTIV' }));

    expect(await screen.findByText('Kannada reviews is being copied to the aiDAPTIV dataset folder.')).toBeInTheDocument();
    expect(marked).toBe(true);
  });

  it('lets_faculty_hide_a_shared_dataset_with_a_reason', async () => {
    let hidden: unknown;
    server.use(
      person(['datasets.use', 'datasets.publish']),
      serveApi(
        `/api/datasets/datasets/${othersId}`,
        detail({ id: othersId, kind: 'shared', licence: 'CC BY 4.0', owner: 'Aarav Sharma', you: { mine: false, can_hide: true } }),
      ),
      serveApi(`/api/datasets/datasets/${othersId}/preview`, preview),
      http.post(`*/api/datasets/datasets/${othersId}/hide`, async ({ request }) => {
        hidden = await request.json();
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: `/datasets/${othersId}` });

    const form = await screen.findByRole('form', { name: 'Hide the dataset' });
    await user.type(within(form).getByRole('textbox', { name: 'Reason' }), 'Contains student phone numbers');
    await user.click(within(form).getByRole('button', { name: 'Hide the dataset' }));

    expect(await screen.findByText('Kannada reviews is hidden from everyone but its owner.')).toBeInTheDocument();
    expect(hidden).toEqual({ reason: 'Contains student phone numbers' });
  });
});

describe('OneDrive', () => {
  it('sends_the_person_to_microsoft_to_connect', async () => {
    const assign = vi.fn();
    const origin = window.location.origin;
    vi.spyOn(window, 'location', 'get').mockReturnValue({ origin, assign } as unknown as Location);
    server.use(
      person(['datasets.use']),
      serveApi('/api/datasets/datasets', list),
      serveApi('/api/datasets/onedrive', notConnected),
      http.post('*/api/datasets/onedrive/connect', () =>
        HttpResponse.json({ open: 'https://login.microsoftonline.com/tenant/oauth2/v2.0/authorize?state=abc' }),
      ),
    );
    const { user } = renderStudio({ plugins, nav, path: '/datasets' });

    await user.click(await screen.findByRole('button', { name: 'Connect OneDrive' }));

    await vi.waitFor(() => {
      expect(assign).toHaveBeenCalledWith('https://login.microsoftonline.com/tenant/oauth2/v2.0/authorize?state=abc');
    });
  });

  it('browses_folders_and_copies_a_file_into_my_datasets', async () => {
    let asked: unknown;
    server.use(
      person(['datasets.use']),
      serveApi('/api/datasets/datasets', list),
      serveApi('/api/datasets/onedrive', { state: 'connected', drive_owner: 'Diya Patel', connected_at: '2026-12-02T09:00:00Z' }),
      http.get('*/api/datasets/onedrive/items', ({ request }) =>
        HttpResponse.json({
          items:
            new URL(request.url).searchParams.get('folder') === 'folder-1'
              ? [{ id: 'file-1', name: 'reviews.csv', folder: false, bytes: 2048, children: 0 }]
              : [{ id: 'folder-1', name: 'Project', folder: true, bytes: 0, children: 1 }],
        }),
      ),
      serveApi('/api/datasets/onedrive/imports', { imports: [] }),
      http.post('*/api/datasets/onedrive/imports', async ({ request }) => {
        asked = await request.json();
        return HttpResponse.json(
          {
            id: uploadId,
            item_name: 'reviews.csv',
            status: 'waiting',
            message: null,
            dataset_id: null,
            created_at: '2026-12-02T09:05:00Z',
          },
          { status: 202 },
        );
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/datasets' });

    expect(await screen.findByText(/Connected to Diya Patel/)).toBeInTheDocument();
    await user.click(await screen.findByRole('button', { name: 'Project/' }));
    const files = await screen.findByRole('table', { name: 'OneDrive: Project' });
    expect(files).toHaveTextContent('2 KB');
    await user.click(within(files).getByRole('button', { name: 'Copy reviews.csv to my datasets' }));

    expect(await screen.findByText(/Copying reviews.csv/)).toBeInTheDocument();
    expect(asked).toEqual({ item_id: 'file-1', dataset_id: null });
  });

  it('stays_out_of_the_way_when_onedrive_import_is_off', async () => {
    server.use(
      person(['datasets.use']),
      serveApi('/api/datasets/datasets', list),
      serveApi('/api/datasets/onedrive', { state: 'off', drive_owner: null, connected_at: null }),
    );
    renderStudio({ plugins, nav, path: '/datasets' });

    await screen.findByRole('table', { name: 'Datasets' });
    expect(screen.queryByRole('heading', { name: 'Import from OneDrive' })).not.toBeInTheDocument();
  });

  it('still_lets_a_connected_person_disconnect_when_onedrive_import_is_off', async () => {
    let disconnected = false;
    server.use(
      person(['datasets.use']),
      serveApi('/api/datasets/datasets', list),
      http.get('*/api/datasets/onedrive', () =>
        HttpResponse.json(
          disconnected
            ? { state: 'off', drive_owner: null, connected_at: null }
            : { state: 'off', drive_owner: 'Diya Patel', connected_at: '2026-12-02T09:00:00Z' },
        ),
      ),
      http.delete('*/api/datasets/onedrive', () => {
        disconnected = true;
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/datasets' });

    expect(await screen.findByText(/Your administrator has turned off OneDrive import/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Connect OneDrive' })).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Disconnect OneDrive' }));
    expect(disconnected).toBe(false);
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Disconnect' }));

    expect(await screen.findByText(/OneDrive is disconnected/)).toBeInTheDocument();
    await vi.waitFor(() => {
      expect(screen.queryByRole('heading', { name: 'Import from OneDrive' })).not.toBeInTheDocument();
    });
    expect(disconnected).toBe(true);
  });
});

describe('dataset storage (admin)', () => {
  it('shows_how_much_each_person_uses', async () => {
    server.use(
      person(['datasets.oversee']),
      serveApi('/api/datasets/usage', {
        people: [
          {
            person_id: '0190c4a2-3333-7000-8000-000000000003',
            name: 'Diya Patel',
            used_bytes: GIB / 2,
            limit_bytes: 2 * GIB,
            datasets: 3,
          },
        ],
        total_bytes: GIB / 2,
      }),
    );
    renderStudio({ plugins, nav: adminNav, path: '/admin/datasets' });

    const table = await screen.findByRole('table', { name: 'Dataset storage by person' });
    expect(table).toHaveTextContent('Diya Patel');
    expect(table).toHaveTextContent('512.0 MB of 2.0 GB');
    expect(screen.getByText(/All datasets together use/)).toHaveTextContent('512.0 MB');
  });
});
