"""Made-up payment reminder writer of the Acme billing desk (acme-ai-sample, #458): the model id is
imported from another file, which the extractor does not follow."""

from langchain_openai import ChatOpenAI

from .settings import REMINDER_MODEL

llm = ChatOpenAI(model=REMINDER_MODEL)  # planted: py-unresolved-model-id
llm.get_num_tokens("acme ticket")  # planted: no-entry-twin-of-py-unresolved-model-id
