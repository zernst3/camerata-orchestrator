// app/blog/page.tsx
type Post = { id: string; title: string; body: string; createdAt: Date };

export default async function Blog() {
  const posts: Post[] = await prisma.post.findMany({ take: 20, orderBy: { createdAt: "desc" } });
  return (
    <ul>
      {posts.map((post) => (
        <li key={post.id}>
          {post.title}: {post.body.slice(0, 160)}
        </li>
      ))}
    </ul>
  );
}
