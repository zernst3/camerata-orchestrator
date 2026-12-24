// public/sitemap.xml
export const addresses = ["/", "/blog/opening-hours", "/blog/new-menu"];

// src/pages/BlogPost.tsx
export function BlogPost() {
  const { slug } = useParams();
  const { data: post } = useQuery({ queryKey: ["post", slug], queryFn: () => loadPost(slug!) });
  if (!post) return <Spinner />;
  return (
    <article>
      <h1>{post.title}</h1>
      <Markdown>{post.body}</Markdown>
    </article>
  );
}

// src/main.tsx
createRoot(document.getElementById("root")!).render(<App />);
