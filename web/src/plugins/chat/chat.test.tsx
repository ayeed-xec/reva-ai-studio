import { screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { failApi, holdApi, serveApi, streamChat } from '../../mocks/handlers';
import { r0FacultyNav } from '../../mocks/navigation';
import { studentModel } from '../../mocks/r0';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';

describe('chat', () => {
  it('shows_loading_while_the_models_are_fetched', async () => {
    server.use(holdApi('/api/chat/models'));
    renderStudio({ plugins, path: '/chat' });

    expect(await screen.findByText('Loading the models')).toBeInTheDocument();
  });

  it('streams_the_answer_into_the_conversation', async () => {
    const { user } = renderStudio({ plugins, path: '/chat' });

    await user.type(await screen.findByRole('textbox', { name: 'Message' }), 'What is gradient descent?');
    await user.click(screen.getByRole('button', { name: 'Send' }));

    const conversation = await screen.findByRole('list', { name: 'Conversation' });
    expect(await within(conversation).findByText('Gradient descent steps downhill.')).toBeInTheDocument();
    expect(within(conversation).getByText('What is gradient descent?')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'New chat' })).toBeEnabled();
  });

  it('says_when_the_answer_reached_the_length_limit', async () => {
    server.use(
      streamChat([
        'event: token\ndata: {"text":"Gradient"}\n\n',
        'event: done\ndata: {"reason":"length","prompt_tokens":4,"completion_tokens":1}\n\n',
      ]),
    );
    const { user } = renderStudio({ plugins, path: '/chat' });

    await user.type(await screen.findByRole('textbox', { name: 'Message' }), 'Explain backpropagation');
    await user.click(screen.getByRole('button', { name: 'Send' }));

    expect(await screen.findByText(/was cut short/)).toBeInTheDocument();
  });

  it('shows_the_reason_when_the_model_service_is_down', async () => {
    server.use(failApi('/api/chat/completions', 503, 'The model service is not answering.', 'post'));
    const { user } = renderStudio({ plugins, path: '/chat' });

    await user.type(await screen.findByRole('textbox', { name: 'Message' }), 'Hello');
    await user.click(screen.getByRole('button', { name: 'Send' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('The model service is not answering.');
  });

  it('says_when_no_model_is_served', async () => {
    server.use(serveApi('/api/chat/models', { models: [] }));
    renderStudio({ plugins, path: '/chat' });

    expect(await screen.findByRole('heading', { name: 'No chat model is being served' })).toBeInTheDocument();
  });

  it('offers_retry_when_the_models_cannot_be_loaded', async () => {
    server.use(failApi('/api/chat/models', 503, 'Inference is starting.'));
    renderStudio({ plugins, path: '/chat' });

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('The model list could not be loaded');
    expect(within(alert).getByRole('button', { name: 'Try again' })).toBeInTheDocument();
  });

  it('shows_denied_when_the_server_refuses_chat', async () => {
    server.use(failApi('/api/chat/models', 403, 'chat.use is required'));
    renderStudio({ plugins, path: '/chat' });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});

describe('models', () => {
  it('lists_the_student_models_for_faculty', async () => {
    renderStudio({ plugins, nav: r0FacultyNav, path: '/models' });

    const table = await screen.findByRole('table', { name: 'Chat models on the student tier' });
    expect(within(table).getByText(studentModel)).toBeInTheDocument();
  });

  it('says_when_no_model_is_served', async () => {
    server.use(serveApi('/api/chat/models', { models: [] }));
    renderStudio({ plugins, path: '/models' });

    expect(await screen.findByRole('heading', { name: 'No chat model is being served' })).toBeInTheDocument();
  });

  it('shows_loading_while_the_models_are_fetched', async () => {
    server.use(holdApi('/api/chat/models'));
    renderStudio({ plugins, path: '/models' });
    expect(await screen.findByText('Loading the models')).toBeInTheDocument();
  });

  it('shows_denied_when_the_server_refuses', async () => {
    server.use(failApi('/api/chat/models', 403, 'chat.use is required'));
    renderStudio({ plugins, path: '/models' });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });

  it('offers_retry_when_the_models_cannot_be_loaded', async () => {
    server.use(failApi('/api/chat/models', 503, 'Inference is starting.'));
    renderStudio({ plugins, path: '/models' });

    expect(await screen.findByRole('alert')).toHaveTextContent('Inference is starting.');
  });
});
