"""문구 치환 도우미 — 소스 고치기를 스크립트로 정형화한다(docs/15 §4).

rustfmt가 줄을 바꿔도 맞도록 공백을 전부 무시하고(줄 나눔 때 붙는 끝 쉼표도) 찾는다. 정확히 한 곳만 맞아야 한다(아니면 멈춘다).
쓰는 법:  from patch import File;  f = File('경로');  f.sub('옛 문구', '새 문구');  f.save()
"""
import re


class File:
    def __init__(self, path):
        self.path = path
        with open(path, encoding='utf-8') as fh:
            self.text = fh.read()

    @staticmethod
    def _flex(old):
        """글을 정규식으로 — 공백은 전부 무시하고, 닫는 괄호 앞의 끝 쉼표 하나를 허용한다."""
        out = []
        for ch in ''.join(old.split()):
            if ch in ')]}':
                out.append(r',?\s*')
            out.append(re.escape(ch) + r'\s*')
        pattern = ''.join(out)
        return pattern[:-3] if pattern.endswith(r'\s*') else pattern

    def sub(self, old, new):
        """`old`(공백 무시)를 `new`로 바꾼다. 정확히 한 번 나와야 한다."""
        found = re.findall(self._flex(old), self.text)
        assert len(found) == 1, f'{self.path}: {len(found)} matches for: {old[:70]!r}'
        self.text = re.sub(self._flex(old), lambda _m: new, self.text)
        return self

    def before(self, anchor, new):
        """`anchor` 바로 앞에 `new`를 넣는다."""
        m = re.findall(self._flex(anchor), self.text)
        assert len(m) == 1, f'{self.path}: {len(m)} matches for: {anchor[:70]!r}'
        self.text = re.sub(self._flex(anchor), lambda m: new + m.group(0), self.text)
        return self

    def after(self, anchor, new):
        """`anchor` 바로 뒤에 `new`를 넣는다."""
        m = re.findall(self._flex(anchor), self.text)
        assert len(m) == 1, f'{self.path}: {len(m)} matches for: {anchor[:70]!r}'
        self.text = re.sub(self._flex(anchor), lambda m: m.group(0) + new, self.text)
        return self

    def save(self):
        with open(self.path, 'w', encoding='utf-8', newline='\n') as fh:
            fh.write(self.text)
