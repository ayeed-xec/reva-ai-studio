import { serve, settingsFromEnvironment } from '@reva-studio/extension';
import extension from './extension.ts';

const settings = settingsFromEnvironment();
const listening = await serve(await extension.handler(settings), settings.port);
process.stdout.write(`${extension.definition.name} listens on ${listening.url} for the host at ${settings.hostUrl}.\n`);
