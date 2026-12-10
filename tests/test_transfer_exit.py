from types import SimpleNamespace

def test_close_requires_an_explicit_choice_during_a_transfer(monkeypatch):
    from harbor import files

    shown = []

    class Dialog:
        def __init__(self, **_):
            self.answers = {}

        def add_response(self, response, label):
            self.answers[response] = label

        def set_default_response(self, response):
            assert response == "keep"

        def set_close_response(self, response):
            assert response == "keep"

        def set_response_appearance(self, *_):
            pass

        def connect(self, _signal, handler):
            self.callback = handler

        def present(self, owner):
            shown.append(owner)

    monkeypatch.setattr(files.Adw, "AlertDialog", Dialog)
    closed = []
    window = SimpleNamespace(ops=SimpleNamespace(jobs=[object()]), close=lambda: closed.append(True))

    assert files.FilesWindow._on_close_request(window)
    assert files.FilesWindow._on_close_request(window)
    assert shown == [window]
    prompt = window._exit_transfer_prompt
    assert prompt.answers == {"keep": "Keep Transferring", "close": "Cancel Transfers and Close"}
    prompt.callback(prompt, "keep")
    assert not closed

    assert files.FilesWindow._on_close_request(window)
    prompt = window._exit_transfer_prompt
    prompt.callback(prompt, "close")
    assert closed == [True]
    assert window._exit_transfers_confirmed
