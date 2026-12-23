// src/pages/PostPage.tsx
export function PostPage({ id }: { id: string }) {
  const { data: post } = useQuery({ queryKey: ["post", id], queryFn: () => getPost(id) });
  if (!post) return <Spinner />;
  return (
    <>
      <Article post={post} />
      <Comments postId={id} />
    </>
  );
}

// src/components/Comments.tsx
export function Comments({ postId }: { postId: string }) {
  const { data = [] } = useQuery({
    queryKey: ["comments", postId],
    queryFn: () => getComments(postId),
  });
  return <ul>{data.map((c) => <li key={c.id}>{c.text}</li>)}</ul>;
}
