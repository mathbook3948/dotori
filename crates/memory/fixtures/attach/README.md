# 사실 붙이기 평가

메시지에 붙일 사실을 고르는 방식을 재는 자료다. 사람과 사실, 질문은 모두 지어냈다.

- `ko.json`, `en.json`: 기억에 든 사실(`facts`), 끝난 사실(`ended`), 질문(`cases`)이다. 질문의 `query`는 앞선 대화 몇 줄과 메시지를 이은 글이다. `expect`는 붙어야 하는 사실, `allowed`는 붙어도 괜찮은 사실이다. 둘에 없는 사실이 붙으면 상관없는 사실로 센다.
- `ko.vectors`, `en.vectors`: 각 언어의 로컬 임베딩 모델이 만든 벡터다. 사실, 끝난 사실, 질문 순서로 384개씩 부호 있는 8비트 수로 적는다.
- 글을 바꾸면 `attach.test.rs`의 `the_models_on_this_pc_make_the_vectors_again`을 돌려 벡터를 다시 만든다.
