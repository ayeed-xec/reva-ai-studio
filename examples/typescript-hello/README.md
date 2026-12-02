# Hello from TypeScript

An extension that adds a **Hello** page, a `GET /greeting` route and a reaction to `labs.published` (it counts published labs in the host's key-value store).

```bash
npm --prefix ../../sdk/typescript ci
npm --prefix ../../sdk/typescript run build
npm install
npm run dev
```

Then, in another terminal:

```bash
curl http://127.0.0.1:8790/api/ext/hellots/greeting
curl -X POST -d '{}' http://127.0.0.1:8790/fake/events/labs.published
```

Run the checks with `npm test`.
