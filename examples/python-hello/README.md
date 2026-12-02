# Hello from Python

An extension that adds a **Hello** page, a `GET /greeting` route and a reaction to `labs.published` (it counts published labs in the host's key-value store).

```bash
pip install -e ../../sdk/python
python -m studio_extension.fake_host plugin.json -- python hello.py
```

Then, in another terminal:

```bash
curl http://127.0.0.1:8790/api/ext/hellopy/greeting
curl -X POST -d '{}' http://127.0.0.1:8790/fake/events/labs.published
```

Run the checks with `pip install -e '../../sdk/python[test]'` and `python -m unittest`.
