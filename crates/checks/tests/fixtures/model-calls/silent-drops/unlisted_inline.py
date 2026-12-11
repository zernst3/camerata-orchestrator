from anthropic import AnthropicNext


def reply(model):
    return AnthropicNext().messages.create(model=model, max_tokens=5, messages=[])
