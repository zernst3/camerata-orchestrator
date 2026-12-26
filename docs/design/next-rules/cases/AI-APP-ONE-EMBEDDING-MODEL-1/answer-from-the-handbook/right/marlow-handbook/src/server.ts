import express, { type NextFunction, type Request, type Response } from 'express';
import { ZodError } from 'zod';
import { signedIn } from './base.js';
import { handbook } from './handbook.js';
import { search } from './search.js';

const app = express();
app.disable('x-powered-by');
app.use(express.json({ limit: '120kb' }));
app.use(signedIn);
app.use(handbook);
app.use('/search', search);

app.use((error: unknown, _req: Request, res: Response, next: NextFunction) => {
  if (res.headersSent) return next(error);
  if (error instanceof ZodError) {
    return void res.status(400).json({ message: 'Please check what you entered.' });
  }
  console.error(error);
  res.status(500).json({ message: 'That did not work. Please try again.' });
});

app.listen(Number(process.env.PORT ?? 8080));
